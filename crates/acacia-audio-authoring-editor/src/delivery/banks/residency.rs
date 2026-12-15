//! What loading a group costs, measured on a real [`AudioBanks`] of the
//! editor's own: the game is not needed to see a group's memory, its shared
//! clips or what refuses to fit.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use acacia_audio::{
    AudioBankAsset, AudioBankId, AudioBankInfo, AudioBankLease, AudioBankLoadOptions, AudioBanks, AudioClip,
    AudioClipLoadType, AudioCodec, AudioError, AudioMemoryCategory, AudioSampleMemory,
};

use acacia_audio_session_editor::document::DocumentError;
use acacia_audio_session_editor::output::codec_of;

use super::groups::{CatalogAsset, GroupClosure};

/// Longest clip a rehearsal buffers: ten minutes at 48 kHz.
const MAX_FRAMES: u64 = 48_000 * 600;

/// Failure when loading, pinning, referencing, unloading, or limiting audio banks.
#[derive(Debug)]
pub enum BankResidencyError {
    NotLoaded { group: String },
    NoReference { group: String },
    ReadAsset(DocumentError),
    Audio(AudioError),
}

impl From<DocumentError> for BankResidencyError {
    fn from(error: DocumentError) -> Self {
        Self::ReadAsset(error)
    }
}

impl From<AudioError> for BankResidencyError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl fmt::Display for BankResidencyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLoaded { group } => write!(f, "'{group}' is not loaded."),
            Self::NoReference { group } => write!(f, "Nothing holds a reference on '{group}'."),
            Self::ReadAsset(error) => write!(f, "{error}"),
            Self::Audio(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for BankResidencyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadAsset(error) => Some(error),
            Self::Audio(error) => Some(error),
            Self::NotLoaded { .. } | Self::NoReference { .. } => None,
        }
    }
}

#[derive(Default)]
pub struct Residency {
    banks: AudioBanks,
    loaded: BTreeMap<String, AudioBankId>,
    references: BTreeMap<String, Vec<AudioBankLease>>,
    failures: BTreeMap<String, Vec<String>>,
}

impl Residency {
    fn bank(&self, group: &str) -> Result<AudioBankId, BankResidencyError> {
        self.loaded
            .get(group)
            .copied()
            .filter(|bank| self.banks.info(*bank).is_ok())
            .ok_or_else(|| BankResidencyError::NotLoaded {
                group: group.to_owned(),
            })
    }

    /// The clips of the closure, each sharing the payload another bank already
    /// holds. An asset that cannot load is a failure of the group, and the
    /// rest still load, so that all of what does not fit shows at once.
    pub fn load(
        &mut self,
        closure: &GroupClosure,
        mut read: impl FnMut(&CatalogAsset) -> Result<Vec<u8>, BankResidencyError>,
    ) -> Result<(), BankResidencyError> {
        let group = closure.group.name.as_str();
        let bank = self.banks.create(group)?;
        self.loaded.insert(group.to_owned(), bank);
        let mut failures: Vec<String> = closure
            .missing
            .iter()
            .map(|missing| format!("{group}: {} is missing", missing.id))
            .collect();
        for asset in &closure.assets {
            let Ok(codec) = codec_of(Path::new(&asset.path)) else {
                continue;
            };
            if let Err(reason) = self.load_clip(bank, asset, codec, &mut read) {
                failures.push(format!("{group}: {}: {reason}", asset.name));
            }
        }
        self.failures.insert(group.to_owned(), failures);
        Ok(())
    }

    fn load_clip(
        &self,
        bank: AudioBankId,
        asset: &CatalogAsset,
        codec: AudioCodec,
        read: &mut impl FnMut(&CatalogAsset) -> Result<Vec<u8>, BankResidencyError>,
    ) -> Result<(), BankResidencyError> {
        let resident = self
            .loaded
            .values()
            .find_map(|other| self.banks.asset::<AudioClip>(*other, &asset.id).ok());
        if let Some(resident) = resident {
            let shared = AudioBankAsset::try_from(&resident)?;
            self.banks.insert(bank, &asset.id, shared)?;
            return Ok(());
        }
        self.banks.load_clip_bytes(
            bank,
            &asset.id,
            &read(asset)?,
            AudioBankLoadOptions {
                codec,
                load_type: AudioClipLoadType::Buffer,
                max_frames: MAX_FRAMES,
            },
        )?;
        Ok(())
    }

    pub fn set_pinned(&self, group: &str, pinned: bool) -> Result<(), BankResidencyError> {
        self.banks.set_pinned(self.bank(group)?, pinned)?;
        Ok(())
    }

    /// Hold an active reference on the group, the way a playing voice does.
    pub fn retain(&mut self, group: &str) -> Result<(), BankResidencyError> {
        let lease = self.banks.retain(self.bank(group)?)?;
        self.references.entry(group.to_owned()).or_default().push(lease);
        Ok(())
    }

    /// Let go of one reference, which ends a pending unload if it was the last.
    pub fn release(&mut self, group: &str) -> Result<(), BankResidencyError> {
        self.references
            .get_mut(group)
            .and_then(Vec::pop)
            .map(drop)
            .ok_or_else(|| BankResidencyError::NoReference {
                group: group.to_owned(),
            })
    }

    /// Unload the group, which waits for its references.
    pub fn unload(&mut self, group: &str) -> Result<(), BankResidencyError> {
        self.banks.unload(self.bank(group)?)?;
        self.failures.remove(group);
        Ok(())
    }

    pub fn set_limit(&self, bytes: u64) -> Result<(), BankResidencyError> {
        self.banks
            .memory()
            .set_limit(Some(AudioMemoryCategory::Samples), bytes)?;
        Ok(())
    }

    pub fn trim(&self, target_bytes: u64) -> AudioSampleMemory {
        self.banks.trim(target_bytes)
    }

    pub fn banks(&self) -> Vec<AudioBankInfo> {
        self.banks.list()
    }

    pub fn memory(&self) -> AudioSampleMemory {
        self.banks.memory().samples()
    }

    /// Everything that failed to load, a line each.
    pub fn failure_lines(&self) -> String {
        self.failures.values().flatten().cloned().collect::<Vec<_>>().join("\n")
    }
}

/// A line per bank, by name: what it holds and what keeps it resident.
pub fn residency_lines(banks: &[AudioBankInfo]) -> String {
    let mut banks: Vec<&AudioBankInfo> = banks.iter().collect();
    banks.sort_by(|left, right| left.name.cmp(&right.name));
    banks
        .iter()
        .map(|bank| {
            let mut line = format!("{}: {} assets", bank.name, bank.asset_count);
            if bank.pinned {
                line.push_str(", pinned");
            }
            if bank.residency_leases > 0 {
                line.push_str(&format!(", {} references", bank.residency_leases));
            }
            if bank.unloading {
                line.push_str(", unloading");
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The sample budget on one line. An allocation it refused stays counted here,
/// so a failure is visible however long ago it happened.
pub fn memory_line(memory: AudioSampleMemory) -> String {
    let limit = if memory.limit_bytes == u64::MAX {
        "no limit".to_owned()
    } else {
        format!("limit {} B", memory.limit_bytes)
    };
    format!(
        "Resident {} B (PCM {} B, encoded {} B), peak {} B, {limit}, {} rejected",
        memory.resident_bytes(),
        memory.pcm_bytes,
        memory.encoded_bytes,
        memory.peak_bytes,
        memory.rejected_allocations
    )
}
