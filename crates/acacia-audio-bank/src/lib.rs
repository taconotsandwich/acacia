//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.
//!
//! Audio banks: the control thread's registry of loaded clips, events,
//! graphs, snapshots, language documents and surface materials, their
//! residency leases and the sample budget they are charged to.

#![forbid(unsafe_code)]

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

use acacia_audio_clock::ports::ControlHost;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_core::Asset;
use acacia_loader::Handle;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioClip, AudioError};

#[cfg(feature = "test-support")]
pub mod asset;
pub mod engine;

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

use acacia_audio_core::engine::RawId;
use acacia_audio_core::memory::table::Table;
pub use loading::AudioBankLoadOptions;
pub use residency::AudioBankLease;

pub const MAX_AUDIO_BANKS: usize = 128;
pub const MAX_AUDIO_BANK_ASSETS: usize = 4096;
static NEXT_BANK_ID: AtomicU64 = AtomicU64::new(1);

/// A loaded bank, as [`AudioBanks`] hands it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct AudioBank(u64);

impl RawId for AudioBank {
    type Raw = u64;

    fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioBankInfo {
    pub id: AudioBank,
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
#[derive(Default)]
struct Registry<H: ControlHost> {
    banks: Table<AudioBank, Bank>,
    assets: Table<[u8; 16], entries::ResidentAsset<H>>,
    memory: acacia_audio_core::AudioMemory,
    usage: u64,
    language: Option<String>,
}

/// Control-thread bank ownership shared by the state's playback admission and
/// event asset resolver. Unloading a bank releases its references; voices and
/// externally held clips remain valid and remain charged to the sample budget.
#[derive(Clone, Default)]
pub struct AudioBanks<H: ControlHost>(Arc<Mutex<Registry<H>>>);

impl<H: ControlHost> AudioBanks<H> {
    fn lock(&self) -> MutexGuard<'_, Registry<H>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Create an empty, pinned bank under a name no other bank has.
    pub fn create(&self, name: &str) -> Result<AudioBank, AudioError> {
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
            .map(AudioBank)
            .map_err(|_| invalid("bank identities exhausted"))?;
        let memory = registry.memory.clone();
        let name_storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, name.len() as u64)?;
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

    pub(crate) fn info(&self, id: AudioBank) -> Result<AudioBankInfo, AudioError> {
        let registry = self.lock();
        let bank = registry.bank(id)?;
        Ok(bank.info(id))
    }

    /// Every bank, in the order they were created.
    pub fn list(&self) -> Vec<AudioBank> {
        self.lock().banks.iter().map(|(&id, _)| id).collect()
    }

    /// Pinned banks are protected from trim; explicit unload still succeeds,
    /// waiting for existing residency leases when necessary.
    pub(crate) fn set_pinned(&self, id: AudioBank, pinned: bool) -> Result<(), AudioError> {
        self.lock()
            .banks
            .get_mut(&id)
            .ok_or_else(|| invalid("unknown bank"))?
            .pinned = pinned;
        Ok(())
    }

    /// Request unload. Existing leases retain the bank and its lookup entries
    /// until their last owner releases them. New leases and inserts are refused.
    pub(crate) fn unload(&self, id: AudioBank) -> Result<(), AudioError> {
        let mut registry = self.lock();
        let bank = registry.banks.get_mut(&id).ok_or_else(|| invalid("unknown bank"))?;
        if bank.residency_leases != 0 {
            bank.unloading = true;
            return Ok(());
        }
        registry.remove_bank(id);
        registry.memory.samples();
        Ok(())
    }

    /// Unload unpinned banks in least-recently-used order until the target is
    /// met or there are no candidates. Returns resident sample bytes remaining;
    /// retained voices, clips and pinned banks may keep it above the target.
    pub fn trim(&self, target_bytes: u64) -> u64 {
        let mut registry = self.lock();
        loop {
            let resident = registry.memory.samples().resident_bytes();
            if resident <= target_bytes {
                return resident;
            }
            let candidate = registry
                .banks
                .iter()
                .filter(|(_, bank)| !bank.pinned && bank.residency_leases == 0)
                .min_by_key(|(id, bank)| (bank.last_used, **id))
                .map(|(&id, _)| id);
            let Some(id) = candidate else {
                return resident;
            };
            registry.remove_bank(id);
        }
    }

    pub(crate) fn memory(&self) -> acacia_audio_core::AudioMemory {
        self.lock().memory.clone()
    }
}

/// What the device and event crates call on a registry they own: building
/// one on their memory, charging the clips they play, the leases, language
/// switch and inspection their state and plugin keep, and the calls that name
/// a bank by its id, which scripts make on the bank.
pub trait AudioBanksInternal<H: ControlHost>: Sized {
    fn new(memory: acacia_audio_core::AudioMemory) -> Self;

    /// The memory budget the banks reserve from.
    fn memory(&self) -> acacia_audio_core::AudioMemory;

    /// The language documents resolve to. With none selected they resolve to
    /// their `reference`.
    fn language(&self) -> Option<String>;

    /// Resolve a bank entry or a resident original asset UUID. `None` leaves an
    /// ordinary asset reference to the caller's asset server. Explicit missing
    /// bank references and type mismatches are errors rather than fallbacks.
    /// Asked for anything but a language document, a language document resolves
    /// to what it means in the current language.
    fn resolve<T: Asset>(&self, reference: &str) -> Option<Result<Handle<T>, AudioError>>;

    fn admit<'a>(&self, clips: impl IntoIterator<Item = &'a AudioClip>) -> Result<(), AudioError>;

    fn entry(&self, id: AudioBank, name: &str) -> Result<AudioBankAsset<H>, AudioError>;

    /// Select `language` if every resident document's asset in it is resident,
    /// and retain the banks holding them. On failure the selection stands. The
    /// caller drops the leases it held for the old language only after this
    /// returns, outside this lock, because dropping a lease takes the lock.
    fn switch_language(&self, language: &str) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError>;

    fn retain_references<'a>(
        &self,
        references: impl IntoIterator<Item = &'a str>,
        inherited: &[Arc<AudioBankLease<H>>],
    ) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError>;

    /// Language documents are left out of the asset list: `inspect_language`
    /// lists them, and `AudioBankInfo::asset_count` counts them with the rest.
    fn inspect(&self) -> (Vec<AudioBankInfo>, Vec<AudioBankAssetInspection>);

    fn inspect_language(&self) -> (Option<String>, Vec<AudioBankAssetInspection>);

    /// What a bank is called and holds.
    fn info(&self, id: AudioBank) -> Result<AudioBankInfo, AudioError>;

    /// Pinned banks are protected from trim; explicit unload still succeeds,
    /// waiting for existing residency leases when necessary.
    fn set_pinned(&self, id: AudioBank, pinned: bool) -> Result<(), AudioError>;

    /// Request unload. Existing leases retain the bank and its lookup entries
    /// until their last owner releases them. New leases and inserts are refused.
    fn unload(&self, id: AudioBank) -> Result<(), AudioError>;

    /// Retain an immutable loaded asset version under its original identity.
    /// Banks may share that version, but cannot publish conflicting versions
    /// of one identity or use multiple entry names for the same identity.
    fn insert(&self, id: AudioBank, name: &str, asset: AudioBankAsset<H>) -> Result<(), AudioError>;

    /// Return a loaded snapshot handle. Reloading or clearing it cannot change
    /// the version retained by any bank.
    fn asset<T: Asset>(&self, id: AudioBank, name: &str) -> Result<Handle<T>, AudioError>;

    /// The kind of a bank entry.
    fn asset_kind(&self, id: AudioBank, name: &str) -> Result<AudioBankAssetKind, AudioError>;

    /// The names of every entry of a bank.
    fn asset_names(&self, id: AudioBank) -> Result<Vec<String>, AudioError>;

    /// Explicit bank reference for runtime-authored definitions. Imported
    /// definitions may continue using their original asset UUIDs.
    fn asset_reference(&self, id: AudioBank, name: &str) -> Result<String, AudioError>;

    /// Drop one entry of a bank no lease retains.
    fn remove_asset(&self, id: AudioBank, name: &str) -> Result<(), AudioError>;

    /// Decode synchronously on the calling control thread using the existing
    /// codec implementations. The reservation covers decode staging and both
    /// PCM allocations during conversion into shared storage. Errors leave the
    /// bank entry absent. Byte-backed streams retain their encoded allocation;
    /// file-backed streams keep only their path and format metadata.
    fn load_clip(
        &self,
        id: AudioBank,
        name: &str,
        source: StreamSource,
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError>;

    /// Protect the complete bank from trim and entry removal. Explicit unload
    /// becomes pending until all leases have dropped. Each retain is independent.
    fn retain(&self, id: AudioBank) -> Result<AudioBankLease<H>, AudioError>;
}

impl<H: ControlHost> AudioBanksInternal<H> for AudioBanks<H> {
    fn new(memory: acacia_audio_core::AudioMemory) -> Self {
        Self(Arc::new(Mutex::new(Registry {
            memory,
            ..Default::default()
        })))
    }

    fn memory(&self) -> acacia_audio_core::AudioMemory {
        AudioBanks::memory(self)
    }

    fn language(&self) -> Option<String> {
        AudioBanks::language(self)
    }

    fn resolve<T: Asset>(&self, reference: &str) -> Option<Result<Handle<T>, AudioError>> {
        AudioBanks::resolve(self, reference)
    }

    fn admit<'a>(&self, clips: impl IntoIterator<Item = &'a AudioClip>) -> Result<(), AudioError> {
        self.lock().memory.admit(clips)
    }

    fn entry(&self, id: AudioBank, name: &str) -> Result<AudioBankAsset<H>, AudioError> {
        self.lookup(id, name)
    }

    fn switch_language(&self, language: &str) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError> {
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
        let banks = registry.banks.iter().map(|(&id, bank)| bank.info(id)).collect();
        let assets = registry.assets_where(|kind| kind != AudioBankAssetKind::LanguageVariants);
        (banks, assets)
    }

    fn inspect_language(&self) -> (Option<String>, Vec<AudioBankAssetInspection>) {
        let registry = self.lock();
        let documents = registry.assets_where(|kind| kind == AudioBankAssetKind::LanguageVariants);
        (registry.language.clone(), documents)
    }

    fn info(&self, id: AudioBank) -> Result<AudioBankInfo, AudioError> {
        AudioBanks::info(self, id)
    }

    fn set_pinned(&self, id: AudioBank, pinned: bool) -> Result<(), AudioError> {
        AudioBanks::set_pinned(self, id, pinned)
    }

    fn unload(&self, id: AudioBank) -> Result<(), AudioError> {
        AudioBanks::unload(self, id)
    }

    fn insert(&self, id: AudioBank, name: &str, asset: AudioBankAsset<H>) -> Result<(), AudioError> {
        AudioBanks::insert(self, id, name, asset)
    }

    fn asset<T: Asset>(&self, id: AudioBank, name: &str) -> Result<Handle<T>, AudioError> {
        AudioBanks::asset(self, id, name)
    }

    fn asset_kind(&self, id: AudioBank, name: &str) -> Result<AudioBankAssetKind, AudioError> {
        AudioBanks::asset_kind(self, id, name)
    }

    fn asset_names(&self, id: AudioBank) -> Result<Vec<String>, AudioError> {
        AudioBanks::asset_names(self, id)
    }

    fn asset_reference(&self, id: AudioBank, name: &str) -> Result<String, AudioError> {
        AudioBanks::asset_reference(self, id, name)
    }

    fn remove_asset(&self, id: AudioBank, name: &str) -> Result<(), AudioError> {
        AudioBanks::remove_asset(self, id, name)
    }

    fn load_clip(
        &self,
        id: AudioBank,
        name: &str,
        source: StreamSource,
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError> {
        AudioBanks::load_clip(self, id, name, source, options)
    }

    fn retain(&self, id: AudioBank) -> Result<AudioBankLease<H>, AudioError> {
        AudioBanks::retain(self, id)
    }
}

impl<H: ControlHost> Registry<H> {
    fn bank(&self, id: AudioBank) -> Result<&Bank, AudioError> {
        self.banks.get(&id).ok_or_else(|| invalid("unknown bank"))
    }

    fn touch(&mut self) -> u64 {
        if self.usage == u64::MAX {
            let mut order = [(0, AudioBank::from_raw(0)); MAX_AUDIO_BANKS];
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
    fn info(&self, id: AudioBank) -> AudioBankInfo {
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
fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return Err(invalid("names require 1..=256 UTF-8 bytes without control characters"));
    }
    Ok(())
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
