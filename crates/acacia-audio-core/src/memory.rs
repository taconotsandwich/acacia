use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::AudioError;

pub mod buffer;
pub mod error;
pub mod fft;
pub mod samples;
pub mod table;
pub mod vector;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum AudioMemoryCategory {
    Samples,
    Streams,
    Analysis,
    Recording,
    Dsp,
}

const CATEGORIES: usize = 5;

/// Reservations include live allocations and storage admitted for preparation.
/// Peaks measure admitted bytes, not allocator overhead or process RSS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioMemoryUsage {
    pub limit_bytes: u64,
    pub reserved_bytes: u64,
    pub peak_bytes: u64,
    pub rejected_allocations: u64,
}

#[derive(Default)]
struct Counter {
    reserved: AtomicU64,
    peak: AtomicU64,
    rejected: AtomicU64,
}

struct Limits {
    total: u64,
    categories: [u64; CATEGORIES],
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            total: u64::MAX,
            categories: [u64::MAX; CATEGORIES],
        }
    }
}

#[derive(Default)]
struct Shared {
    limits: Mutex<Limits>,
    total: Counter,
    categories: [Counter; CATEGORIES],
}

#[derive(Clone, Default)]
pub(crate) struct MemoryBudget(Arc<Shared>);

impl MemoryBudget {
    pub(crate) fn usage(&self, category: Option<AudioMemoryCategory>) -> AudioMemoryUsage {
        let limits = self
            .0
            .limits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (counter, limit) = self.counter(&limits, category);
        AudioMemoryUsage {
            limit_bytes: limit,
            reserved_bytes: counter.reserved.load(Ordering::Acquire),
            peak_bytes: counter.peak.load(Ordering::Acquire),
            rejected_allocations: counter.rejected.load(Ordering::Acquire),
        }
    }

    pub(crate) fn set_limit(
        &self,
        category: Option<AudioMemoryCategory>,
        bytes: u64,
    ) -> Result<(), AudioError> {
        let mut limits = self
            .0
            .limits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (counter, _) = self.counter(&limits, category);
        let reserved = counter.reserved.load(Ordering::Acquire);
        if reserved > bytes {
            return Err(AudioError::MemoryBudget {
                category,
                requested: reserved,
                available: bytes,
            });
        }
        match category {
            Some(category) => limits.categories[category as usize] = bytes,
            None => limits.total = bytes,
        }
        Ok(())
    }

    fn counter(&self, limits: &Limits, category: Option<AudioMemoryCategory>) -> (&Counter, u64) {
        match category {
            Some(category) => (
                &self.0.categories[category as usize],
                limits.categories[category as usize],
            ),
            None => (&self.0.total, limits.total),
        }
    }

    pub(crate) fn reserve(
        &self,
        category: AudioMemoryCategory,
        bytes: u64,
    ) -> Result<MemoryReservation, AudioError> {
        let limits = self
            .0
            .limits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for target in [Some(category), None] {
            let (counter, limit) = self.counter(&limits, target);
            let available = limit.saturating_sub(counter.reserved.load(Ordering::Acquire));
            if bytes > available {
                increment(&self.0.total.rejected);
                increment(&self.0.categories[category as usize].rejected);
                return Err(AudioError::MemoryBudget {
                    category: target,
                    requested: bytes,
                    available,
                });
            }
        }
        for counter in [&self.0.categories[category as usize], &self.0.total] {
            let admitted = counter.reserved.fetch_add(bytes, Ordering::AcqRel) + bytes;
            counter.peak.fetch_max(admitted, Ordering::AcqRel);
        }
        Ok(MemoryReservation {
            budget: self.clone(),
            category,
            bytes,
        })
    }
}

fn increment(value: &AtomicU64) {
    let _ = value.try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
        Some(value.saturating_add(1))
    });
}

/// Move this into the allocation owner after its storage fields. Release only
/// touches atomics; the existing control-thread reclaimer still owns deallocation.
pub struct MemoryReservation {
    budget: MemoryBudget,
    category: AudioMemoryCategory,
    bytes: u64,
}

impl std::fmt::Debug for MemoryReservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryReservation")
            .field("category", &self.category)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl MemoryReservation {
    pub fn reserve_additional(&self, bytes: u64) -> Result<Self, AudioError> {
        self.budget.reserve(self.category, bytes)
    }

    pub fn grow_to(&mut self, bytes: u64) -> Result<(), AudioError> {
        if bytes > self.bytes {
            let mut extra = self.budget.reserve(self.category, bytes - self.bytes)?;
            self.bytes = bytes;
            extra.bytes = 0;
        }
        Ok(())
    }

    pub fn split(&mut self, bytes: u64) -> Self {
        assert!(
            bytes <= self.bytes,
            "reservation covers the admitted allocation"
        );
        self.bytes -= bytes;
        Self {
            budget: self.budget.clone(),
            category: self.category,
            bytes,
        }
    }
}

impl Drop for MemoryReservation {
    fn drop(&mut self) {
        self.budget.0.categories[self.category as usize]
            .reserved
            .fetch_sub(self.bytes, Ordering::AcqRel);
        self.budget
            .0
            .total
            .reserved
            .fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

/// Control-thread access to the shared engine allocation budget. Limits apply
/// to admitted storage, including preparation headroom; they do not measure RSS,
/// allocator metadata, or memory owned internally by OS backends and plugins.
#[derive(Clone, Default)]
pub struct AudioMemory(Arc<Mutex<samples::SampleMemory>>);

impl AudioMemory {
    fn lock(&self) -> std::sync::MutexGuard<'_, samples::SampleMemory> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// None selects the total; Some selects one category. Dead shared sample
    /// payloads are collected before reporting or admitting control-thread work.
    pub fn usage(&self, category: Option<AudioMemoryCategory>) -> AudioMemoryUsage {
        let mut samples = self.lock();
        samples.collect();
        samples.budget.usage(category)
    }

    /// Reject lowering a limit below retained storage. No playback is stopped
    /// and no bank is implicitly evicted. Zero forbids new nonempty allocations.
    pub fn set_limit(
        &self,
        category: Option<AudioMemoryCategory>,
        bytes: u64,
    ) -> Result<(), AudioError> {
        let mut samples = self.lock();
        samples.collect();
        samples.budget.set_limit(category, bytes)
    }

    pub fn samples(&self) -> crate::AudioSampleMemory {
        self.lock().collect()
    }
}

/// Allocation services shared by the internal audio crates.
/// This trait is not re-exported by the game-facing audio package.
pub trait AudioMemoryInternal {
    fn resample_bank(&self) -> Result<Arc<crate::resample::PreparedBank>, AudioError>;

    /// The KEMAR HRTF dataset this runtime shares at `sample_rate`, built
    /// once by `build` and kept while anything still holds it.
    #[cfg(feature = "hrtf")]
    fn kemar_dataset<T: Send + Sync + 'static>(
        &self,
        sample_rate: u32,
        build: impl FnOnce() -> Result<Arc<T>, AudioError>,
    ) -> Result<Arc<T>, AudioError>;

    fn is_same(&self, other: &Self) -> bool;

    fn reserve(
        &self,
        category: AudioMemoryCategory,
        bytes: u64,
    ) -> Result<MemoryReservation, AudioError>;

    fn untracked_bytes(&self, clip: &crate::AudioClip) -> u64;

    fn allocate_clip(
        &self,
        working_bytes: u64,
        initial: Option<MemoryReservation>,
        build: impl FnOnce() -> Result<crate::AudioClip, AudioError>,
    ) -> Result<crate::AudioClip, AudioError>;

    fn allocate_clip_owner(
        &self,
        build: impl FnOnce() -> Result<crate::AudioClip, AudioError>,
    ) -> Result<Arc<crate::AudioClip>, AudioError>;

    fn allocate_metadata(
        &self,
        bytes: u64,
        build: impl FnOnce() -> Result<crate::AudioClipMetadata, AudioError>,
    ) -> Result<Arc<crate::AudioClipMetadata>, AudioError>;

    fn reserve_sample_export(
        &self,
        layout: &crate::SpeakerLayout,
    ) -> Result<SampleExport, AudioError>;

    fn prepare_path(
        &self,
        path: &Arc<std::path::Path>,
    ) -> Result<Option<samples::PathPreparation>, AudioError>;

    fn finish_path(&self, prepared: samples::PathPreparation);

    fn admit<'a>(
        &self,
        clips: impl IntoIterator<Item = &'a crate::AudioClip>,
    ) -> Result<(), AudioError>;
}

impl AudioMemoryInternal for AudioMemory {
    fn resample_bank(&self) -> Result<Arc<crate::resample::PreparedBank>, AudioError> {
        let mut samples = self.lock();
        samples.collect();
        let budget = samples.budget.clone();
        samples.resampling.get(&budget)
    }

    /// The KEMAR HRTF dataset this runtime shares at `sample_rate`, built
    /// once by `build` and kept while anything still holds it.
    #[cfg(feature = "hrtf")]
    fn kemar_dataset<T: Send + Sync + 'static>(
        &self,
        sample_rate: u32,
        build: impl FnOnce() -> Result<Arc<T>, AudioError>,
    ) -> Result<Arc<T>, AudioError> {
        let budget = {
            let mut samples = self.lock();
            samples.collect();
            if let Some(dataset) = samples.hrtf.get(sample_rate) {
                return Ok(dataset);
            }
            samples.budget.clone()
        };
        let dataset = build()?;
        let mut samples = self.lock();
        samples.collect();
        samples.hrtf.insert(sample_rate, dataset, &budget)
    }

    fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn reserve(
        &self,
        category: AudioMemoryCategory,
        bytes: u64,
    ) -> Result<MemoryReservation, AudioError> {
        let mut samples = self.lock();
        samples.collect();
        samples.budget.reserve(category, bytes)
    }

    fn untracked_bytes(&self, clip: &crate::AudioClip) -> u64 {
        let mut samples = self.lock();
        samples.collect();
        samples.untracked_bytes(clip)
    }

    fn allocate_clip(
        &self,
        working_bytes: u64,
        initial: Option<MemoryReservation>,
        build: impl FnOnce() -> Result<crate::AudioClip, AudioError>,
    ) -> Result<crate::AudioClip, AudioError> {
        let mut reservation = {
            let mut samples = self.lock();
            samples.collect();
            if let Some(mut initial) = initial {
                initial.grow_to(working_bytes)?;
                initial
            } else {
                samples.reserve_working(working_bytes)?
            }
        };
        let clip = build()?;
        self.lock()
            .admit_reserved(&clip, working_bytes, &mut reservation)?;
        Ok(clip)
    }

    fn allocate_clip_owner(
        &self,
        build: impl FnOnce() -> Result<crate::AudioClip, AudioError>,
    ) -> Result<Arc<crate::AudioClip>, AudioError> {
        let prepared = {
            let mut samples = self.lock();
            samples.collect();
            samples::ClipPreparation::new(&samples.budget)?
        };
        let (clip, record) = prepared.finish(build()?);
        self.lock().admit_record(record);
        Ok(clip)
    }

    fn allocate_metadata(
        &self,
        bytes: u64,
        build: impl FnOnce() -> Result<crate::AudioClipMetadata, AudioError>,
    ) -> Result<Arc<crate::AudioClipMetadata>, AudioError> {
        let prepared = {
            let mut samples = self.lock();
            samples.collect();
            samples::MetadataPreparation::new(&samples.budget, bytes)?
        };
        let (metadata, record) = prepared.finish(build()?)?;
        self.lock().admit_record(record);
        Ok(metadata)
    }

    fn reserve_sample_export(
        &self,
        layout: &crate::SpeakerLayout,
    ) -> Result<SampleExport, AudioError> {
        Ok(SampleExport {
            records: self.lock().reserve_export(layout)?,
            memory: self.clone(),
        })
    }

    fn prepare_path(
        &self,
        path: &Arc<std::path::Path>,
    ) -> Result<Option<samples::PathPreparation>, AudioError> {
        self.lock().prepare_path(path)
    }

    fn finish_path(&self, prepared: samples::PathPreparation) {
        self.lock().finish_path(prepared);
    }

    fn admit<'a>(
        &self,
        clips: impl IntoIterator<Item = &'a crate::AudioClip>,
    ) -> Result<(), AudioError> {
        self.lock().admit(clips)
    }
}

pub struct SampleExport {
    records: samples::ExportRecords,
    memory: AudioMemory,
}

impl SampleExport {
    pub fn metadata(&self) -> Arc<crate::AudioClipMetadata> {
        self.records.metadata.clone()
    }

    pub fn admit(
        self,
        clip: &crate::AudioClip,
        reservation: &mut MemoryReservation,
    ) -> Result<(), AudioError> {
        self.memory
            .lock()
            .finish_export(self.records, clip, reservation.bytes, reservation)
    }
}

#[cfg(test)]
#[path = "tests/memory.rs"]
mod tests;

pub fn arc_storage_bytes<T>() -> usize {
    std::alloc::Layout::new::<[usize; 2]>()
        .extend(std::alloc::Layout::new::<T>())
        .expect("fixed Arc layout fits")
        .0
        .pad_to_align()
        .size()
}
