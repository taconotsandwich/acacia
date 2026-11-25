//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.
//!
//! Audio banks: the control thread's registry of loaded clips, events,
//! graphs, snapshots, language documents and surface materials, their
//! residency leases and the sample budget they are charged to.

#[cfg(feature = "test-support")]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::AudioSampleMemory;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioClip, AudioError};

#[cfg(feature = "test-support")]
pub mod asset;

#[cfg(not(feature = "test-support"))]
mod asset;

mod dependencies;

#[cfg(feature = "test-support")]
pub mod entries;

#[cfg(not(feature = "test-support"))]
mod entries;

mod inspection;
pub use inspection::AudioBankAssetInspection;

#[cfg(feature = "test-support")]
pub mod language;

#[cfg(not(feature = "test-support"))]
mod language;

#[cfg(feature = "test-support")]
pub mod loading;

#[cfg(not(feature = "test-support"))]
mod loading;
pub use asset::{AudioBankAsset, AudioBankAssetKind};

#[cfg(feature = "test-support")]
pub mod residency;

#[cfg(not(feature = "test-support"))]
mod residency;

use acacia_audio_core::memory::table::Table;
pub use loading::AudioBankLoadOptions;
pub use residency::AudioBankLease;

pub const MAX_AUDIO_BANKS: usize = 128;
pub const MAX_AUDIO_BANK_ASSETS: usize = 4096;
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
    pub asset_count: usize,
    pub residency_leases: u32,
    pub unloading: bool,
}

struct Bank {
    name: String,
    _name_storage: acacia_audio_core::memory::MemoryReservation,
    pinned: bool,
    entries: Table<String, entries::Entry>,
    last_used: u64,
    residency_leases: u32,
    unloading: bool,
}
test_access! {

#[derive(Default)]
struct Registry<H: ControlHost> {
    banks: Table<AudioBankId, Bank>,
    assets: Table<[u8; 16], entries::ResidentAsset<H>>,
    memory: acacia_audio_core::AudioMemory,
    usage: u64,
    language: Option<String>,
}
}

/// Control-thread bank ownership shared by the state's playback admission and
/// event asset resolver. Unloading a bank releases its references; voices and
/// externally held clips remain valid and remain charged to the sample budget.
#[derive(Clone, Default)]
pub struct AudioBanks<H: ControlHost>(Arc<Mutex<Registry<H>>>);

impl<H: ControlHost> AudioBanks<H> {
    fn lock(&self) -> MutexGuard<'_, Registry<H>> {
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
        let memory = registry.memory.clone();
        let name_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            name.len() as u64,
        )?;
        let last_used = registry.touch();
        let insertion = registry.banks.prepare_insert(&id, &memory)?;
        insertion.commit(std::iter::once((
            id,
            Bank {
                name: name.to_owned(),
                _name_storage: name_storage,
                pinned: true,
                entries: Table::default(),
                last_used,
                residency_leases: 0,
                unloading: false,
            },
        )));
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
        registry.remove_bank(id);
        registry.memory.samples();
        Ok(())
    }

    /// Unload unpinned banks in least-recently-used order until the target is
    /// met or there are no candidates. Returns actual remaining residency;
    /// retained voices, clips and pinned banks may keep it above the target.
    pub fn trim(&self, target_bytes: u64) -> AudioSampleMemory {
        let mut registry = self.lock();
        loop {
            let memory = registry.memory.samples();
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
            registry.remove_bank(id);
        }
    }

    pub fn memory(&self) -> acacia_audio_core::AudioMemory {
        self.lock().memory.clone()
    }
}

/// What the device and event crates call on a registry they own: building
/// one on their memory, charging the clips they play, and the leases,
/// language switch and inspection their state and plugin keep.
pub trait AudioBanksInternal<H: ControlHost>: Sized {
    fn new(memory: acacia_audio_core::AudioMemory) -> Self;

    fn admit<'a>(&self, clips: impl IntoIterator<Item = &'a AudioClip>) -> Result<(), AudioError>;

    fn entry(&self, id: AudioBankId, name: &str) -> Result<AudioBankAsset<H>, AudioError>;

    /// Select `language` if every resident document's asset in it is resident,
    /// and retain the banks holding them. On failure the selection stands. The
    /// caller drops the leases it held for the old language only after this
    /// returns, outside this lock, because dropping a lease takes the lock.
    fn switch_language(
        &self,
        language: &str,
    ) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError>;

    fn retain_references<'a>(
        &self,
        references: impl IntoIterator<Item = &'a str>,
        inherited: &[Arc<AudioBankLease<H>>],
    ) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError>;

    /// Language documents are left out of the asset list: `inspect_language`
    /// lists them, and `AudioBankInfo::asset_count` counts them with the rest.
    fn inspect(&self) -> (Vec<AudioBankInfo>, Vec<AudioBankAssetInspection>);

    fn inspect_language(&self) -> (Option<String>, Vec<AudioBankAssetInspection>);
}

impl<H: ControlHost> AudioBanksInternal<H> for AudioBanks<H> {
    fn new(memory: acacia_audio_core::AudioMemory) -> Self {
        Self(Arc::new(Mutex::new(Registry {
            memory,
            ..Default::default()
        })))
    }

    fn admit<'a>(&self, clips: impl IntoIterator<Item = &'a AudioClip>) -> Result<(), AudioError> {
        self.lock().memory.admit(clips)
    }

    fn entry(&self, id: AudioBankId, name: &str) -> Result<AudioBankAsset<H>, AudioError> {
        self.lookup(id, name)
    }

    fn switch_language(
        &self,
        language: &str,
    ) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError> {
        self.switch(language)
    }

    fn retain_references<'a>(
        &self,
        references: impl IntoIterator<Item = &'a str>,
        inherited: &[Arc<AudioBankLease<H>>],
    ) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError> {
        self.retain_locked(&mut self.lock(), references, inherited)
    }

    fn inspect(&self) -> (Vec<AudioBankInfo>, Vec<AudioBankAssetInspection>) {
        let registry = self.lock();
        let banks = registry
            .banks
            .iter()
            .map(|(&id, bank)| bank.info(id))
            .collect();
        let assets = registry.assets_where(|kind| kind != AudioBankAssetKind::LanguageVariants);
        (banks, assets)
    }

    fn inspect_language(&self) -> (Option<String>, Vec<AudioBankAssetInspection>) {
        let registry = self.lock();
        let documents = registry.assets_where(|kind| kind == AudioBankAssetKind::LanguageVariants);
        (registry.language.clone(), documents)
    }
}

impl<H: ControlHost> Registry<H> {
    fn bank(&self, id: AudioBankId) -> Result<&Bank, AudioError> {
        self.banks.get(&id).ok_or_else(|| invalid("unknown bank"))
    }

    fn touch(&mut self) -> u64 {
        if self.usage == u64::MAX {
            let mut order = [(0, AudioBankId(0)); MAX_AUDIO_BANKS];
            let order = &mut order[..self.banks.len()];
            for (target, (&id, bank)) in order.iter_mut().zip(self.banks.iter()) {
                *target = (bank.last_used, id);
            }
            order.sort_unstable();
            for (index, &(_, id)) in order.iter().enumerate() {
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
            asset_count: self.entries.len(),
            residency_leases: self.residency_leases,
            unloading: self.unloading,
        }
    }

    fn can_insert(&self, name: &str) -> Result<(), AudioError> {
        if self.unloading {
            return Err(invalid("bank unload is pending"));
        }
        if self.entries.contains_key(name) {
            return Err(invalid("bank asset name already exists"));
        }
        if self.entries.len() >= MAX_AUDIO_BANK_ASSETS {
            return Err(invalid("bank asset capacity exhausted"));
        }
        Ok(())
    }
}
test_access! {

fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return Err(invalid(
            "names require 1..=256 UTF-8 bytes without control characters",
        ));
    }
    Ok(())
}
}

/// The error every bank refusal reports, for the FFI's own bank refusals.
pub fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio bank",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/banks.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "tests/banks/storage.rs"]
pub(crate) mod storage_tests;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/bank_loading.rs"]
mod loading_tests;
