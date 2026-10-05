use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

use acacia_core::AssetId;
use acacia_loader::Handle;

use crate::{AudioClip, AudioError};

mod loading;
mod memory;
mod residency;
pub use loading::AudioBankLoadOptions;
pub use memory::AudioSampleMemory;
pub use residency::AudioBankLease;

pub const MAX_AUDIO_BANKS: usize = 128;
pub const MAX_AUDIO_BANK_CLIPS: usize = 4096;
static NEXT_BANK_ID: AtomicU64 = AtomicU64::new(1);

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct AudioBankId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioBankInfo {
    pub id: AudioBankId,
    pub name: String,
    pub pinned: bool,
    pub clip_count: usize,
    pub residency_leases: u32,
    pub unloading: bool,
}

struct Bank {
    name: String,
    pinned: bool,
    clips: BTreeMap<String, Handle<AudioClip>>,
    last_used: u64,
    residency_leases: u32,
    unloading: bool,
}

#[derive(Default)]
struct Registry {
    banks: BTreeMap<AudioBankId, Bank>,
    memory: memory::SampleMemory,
    usage: u64,
}

/// Control-thread bank ownership shared by the state's playback admission and
/// event asset resolver. Unloading a bank releases its references; voices and
/// externally held clips remain valid and remain charged to the sample budget.
#[derive(Clone, Default)]
pub struct AudioBanks(Arc<Mutex<Registry>>);

impl AudioBanks {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn create(&self, name: &str) -> Result<AudioBankId, AudioError> {
        validate_name(name)?;
        let mut registry = self.lock();
        if registry.banks.len() >= MAX_AUDIO_BANKS {
            return Err(invalid("bank capacity exhausted"));
        }
        if registry.banks.values().any(|bank| bank.name == name) {
            return Err(invalid("bank name is already registered"));
        }
        let id = NEXT_BANK_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map(AudioBankId)
            .map_err(|_| invalid("bank identities exhausted"))?;
        let last_used = registry.touch();
        registry.banks.insert(
            id,
            Bank {
                name: name.to_owned(),
                pinned: true,
                clips: BTreeMap::new(),
                last_used,
                residency_leases: 0,
                unloading: false,
            },
        );
        Ok(id)
    }

    pub fn info(&self, id: AudioBankId) -> Result<AudioBankInfo, AudioError> {
        let registry = self.lock();
        let bank = registry.bank(id)?;
        Ok(bank.info(id))
    }

    pub fn list(&self) -> Vec<AudioBankInfo> {
        self.lock()
            .banks
            .iter()
            .map(|(&id, bank)| bank.info(id))
            .collect()
    }

    /// Retain a loaded clip without copying its samples. Duplicate entry names
    /// are rejected; remove the previous entry explicitly before replacing it.
    pub fn insert_clip(
        &self,
        id: AudioBankId,
        name: &str,
        clip: &AudioClip,
    ) -> Result<(), AudioError> {
        validate_name(name)?;
        crate::state::validate_clip(clip, clip.sample_rate)?;
        let mut registry = self.lock();
        registry.bank(id)?.can_insert(name)?;
        registry.memory.admit([clip])?;
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(clip.clone());
        let used = registry.touch();
        let bank = registry.banks.get_mut(&id).expect("validated bank");
        bank.last_used = used;
        bank.clips.insert(name.to_owned(), handle);
        Ok(())
    }

    /// Return a loaded snapshot handle sharing the sample payload. Reloading or
    /// clearing that handle cannot mutate the bank and bypass its budget.
    pub fn clip(&self, id: AudioBankId, name: &str) -> Result<Handle<AudioClip>, AudioError> {
        let mut registry = self.lock();
        let clip = registry
            .bank(id)?
            .clips
            .get(name)
            .ok_or_else(|| invalid("unknown bank clip"))?;
        let snapshot = Handle::new(clip.id());
        snapshot.set_loading();
        snapshot.set_loaded((*clip.get().expect("bank retains a loaded clip")).clone());
        let used = registry.touch();
        registry
            .banks
            .get_mut(&id)
            .expect("validated bank")
            .last_used = used;
        Ok(snapshot)
    }

    pub fn clip_names(&self, id: AudioBankId) -> Result<Vec<String>, AudioError> {
        Ok(self.lock().bank(id)?.clips.keys().cloned().collect())
    }

    /// Reference accepted by the event layer's ordinary clip resolver.
    pub fn clip_reference(&self, id: AudioBankId, name: &str) -> Result<String, AudioError> {
        self.clip(id, name)?;
        Ok(format!("bank:{}/{}", id.0, name))
    }

    pub(crate) fn resolve_clip(
        &self,
        reference: &str,
    ) -> Option<Result<Handle<AudioClip>, AudioError>> {
        let bank = reference.strip_prefix("bank:")?;
        Some((|| {
            let (id, name) = bank
                .split_once('/')
                .ok_or_else(|| invalid("invalid bank clip reference"))?;
            let id = id
                .parse::<u64>()
                .map_err(|_| invalid("invalid bank clip identity"))?;
            self.clip(AudioBankId(id), name)
        })())
    }

    pub fn remove_clip(&self, id: AudioBankId, name: &str) -> Result<(), AudioError> {
        let mut registry = self.lock();
        let bank = registry
            .banks
            .get_mut(&id)
            .ok_or_else(|| invalid("unknown bank"))?;
        if bank.residency_leases != 0 {
            return Err(invalid("bank entries are retained by residency leases"));
        }
        bank.clips
            .remove(name)
            .ok_or_else(|| invalid("unknown bank clip"))?;
        registry.memory.collect();
        Ok(())
    }

    /// Pinned banks are protected from trim; explicit unload still succeeds,
    /// waiting for existing residency leases when necessary.
    pub fn set_pinned(&self, id: AudioBankId, pinned: bool) -> Result<(), AudioError> {
        self.lock()
            .banks
            .get_mut(&id)
            .ok_or_else(|| invalid("unknown bank"))?
            .pinned = pinned;
        Ok(())
    }

    /// Request unload. Existing leases retain the bank and its lookup entries
    /// until their last owner releases them. New leases and inserts are refused.
    pub fn unload(&self, id: AudioBankId) -> Result<(), AudioError> {
        let mut registry = self.lock();
        let bank = registry
            .banks
            .get_mut(&id)
            .ok_or_else(|| invalid("unknown bank"))?;
        if bank.residency_leases != 0 {
            bank.unloading = true;
            return Ok(());
        }
        registry.banks.remove(&id);
        registry.memory.collect();
        Ok(())
    }

    /// Unload unpinned banks in least-recently-used order until the target is
    /// met or there are no candidates. Returns actual remaining residency;
    /// retained voices, clips and pinned banks may keep it above the target.
    pub fn trim(&self, target_bytes: u64) -> AudioSampleMemory {
        let mut registry = self.lock();
        loop {
            let memory = registry.memory.collect();
            if memory.resident_bytes() <= target_bytes {
                return memory;
            }
            let candidate = registry
                .banks
                .iter()
                .filter(|(_, bank)| !bank.pinned && bank.residency_leases == 0)
                .min_by_key(|(id, bank)| (bank.last_used, **id))
                .map(|(&id, _)| id);
            let Some(id) = candidate else {
                return memory;
            };
            registry.banks.remove(&id);
        }
    }

    pub fn sample_memory(&self) -> AudioSampleMemory {
        self.lock().memory.collect()
    }

    /// Reject a lower limit while live allocations exceed it. No bank or voice
    /// is implicitly stopped or evicted by a budget change. Zero allows only
    /// disk streams and sources without resident sample payloads.
    pub fn set_sample_memory_limit(&self, bytes: u64) -> Result<(), AudioError> {
        self.lock().memory.set_limit(bytes)
    }

    pub(crate) fn admit<'a>(
        &self,
        clips: impl IntoIterator<Item = &'a AudioClip>,
    ) -> Result<(), AudioError> {
        self.lock().memory.admit(clips)
    }
}

impl Registry {
    fn bank(&self, id: AudioBankId) -> Result<&Bank, AudioError> {
        self.banks.get(&id).ok_or_else(|| invalid("unknown bank"))
    }

    fn touch(&mut self) -> u64 {
        if self.usage == u64::MAX {
            let mut order: Vec<_> = self
                .banks
                .iter()
                .map(|(&id, bank)| (bank.last_used, id))
                .collect();
            order.sort_unstable();
            for (index, (_, id)) in order.into_iter().enumerate() {
                self.banks.get_mut(&id).expect("existing bank").last_used = index as u64;
            }
            self.usage = self.banks.len() as u64;
        }
        self.usage += 1;
        self.usage
    }
}

impl Bank {
    fn info(&self, id: AudioBankId) -> AudioBankInfo {
        AudioBankInfo {
            id,
            name: self.name.clone(),
            pinned: self.pinned,
            clip_count: self.clips.len(),
            residency_leases: self.residency_leases,
            unloading: self.unloading,
        }
    }

    fn can_insert(&self, name: &str) -> Result<(), AudioError> {
        if self.unloading {
            return Err(invalid("bank unload is pending"));
        }
        if self.clips.contains_key(name) {
            return Err(invalid("bank clip already exists"));
        }
        if self.clips.len() >= MAX_AUDIO_BANK_CLIPS {
            return Err(invalid("bank clip capacity exhausted"));
        }
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return Err(invalid(
            "names require 1..=256 UTF-8 bytes without control characters",
        ));
    }
    Ok(())
}

pub(crate) fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio bank",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/banks.rs"]
mod tests;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/bank_loading.rs"]
mod loading_tests;
