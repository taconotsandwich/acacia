//! What loading a group costs, measured on a real [`AudioBanks`] of the
//! editor's own: the game is not needed to see a group's memory, its shared
//! clips or what refuses to fit.

use std::collections::BTreeMap;
use std::path::Path;

use acacia_audio::{
    AudioBankAsset, AudioBankId, AudioBankInfo, AudioBankLease, AudioBankLoadOptions, AudioBanks,
    AudioClip, AudioClipLoadType, AudioCodec, AudioMemoryCategory, AudioSampleMemory,
};

use super::groups::{CatalogAsset, GroupClosure};

/// Longest clip a rehearsal buffers: ten minutes at 48 kHz.
const MAX_FRAMES: u64 = 48_000 * 600;

fn codec_of(path: &str) -> Option<AudioCodec> {
    let extension = Path::new(path).extension()?.to_str()?;
    match extension.to_ascii_lowercase().as_str() {
        "wav" => Some(AudioCodec::Wav),
        "ogg" => Some(AudioCodec::Vorbis),
        "opus" => Some(AudioCodec::Opus),
        "flac" => Some(AudioCodec::Flac),
        "qoa" => Some(AudioCodec::Qoa),
        "mp3" => Some(AudioCodec::Mp3),
        _ => None,
    }
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Default)]
pub struct Residency {
    banks: AudioBanks,
    loaded: BTreeMap<String, AudioBankId>,
    references: BTreeMap<String, Vec<AudioBankLease>>,
    failures: BTreeMap<String, Vec<String>>,
}

impl Residency {
    fn bank(&self, group: &str) -> Result<AudioBankId, String> {
        self.loaded
            .get(group)
            .copied()
            .filter(|bank| self.banks.info(*bank).is_ok())
            .ok_or_else(|| format!("'{group}' is not loaded."))
    }

    /// The clips of the closure, each sharing the payload another bank already
    /// holds. An asset that cannot load is a failure of the group, and the
    /// rest still load, so that all of what does not fit shows at once.
    pub fn load(
        &mut self,
        closure: &GroupClosure,
        mut read: impl FnMut(&CatalogAsset) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let group = closure.group.name.as_str();
        let bank = self.banks.create(group).map_err(message)?;
        self.loaded.insert(group.to_owned(), bank);
        let mut failures: Vec<String> = closure
            .missing
            .iter()
            .map(|missing| format!("{group}: {} is missing", missing.id))
            .collect();
        for asset in &closure.assets {
            let Some(codec) = codec_of(&asset.path) else {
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
        read: &mut impl FnMut(&CatalogAsset) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let resident = self
            .loaded
            .values()
            .find_map(|other| self.banks.asset::<AudioClip>(*other, &asset.id).ok());
        if let Some(resident) = resident {
            let shared = AudioBankAsset::try_from(&resident).map_err(message)?;
            return self.banks.insert(bank, &asset.id, shared).map_err(message);
        }
        self.banks
            .load_clip_bytes(
                bank,
                &asset.id,
                &read(asset)?,
                AudioBankLoadOptions {
                    codec,
                    load_type: AudioClipLoadType::Buffer,
                    max_frames: MAX_FRAMES,
                },
            )
            .map_err(message)
    }

    pub fn set_pinned(&self, group: &str, pinned: bool) -> Result<(), String> {
        self.banks
            .set_pinned(self.bank(group)?, pinned)
            .map_err(message)
    }

    /// Hold an active reference on the group, the way a playing voice does.
    pub fn retain(&mut self, group: &str) -> Result<(), String> {
        let lease = self.banks.retain(self.bank(group)?).map_err(message)?;
        self.references
            .entry(group.to_owned())
            .or_default()
            .push(lease);
        Ok(())
    }

    /// Let go of one reference, which ends a pending unload if it was the last.
    pub fn release(&mut self, group: &str) -> Result<(), String> {
        self.references
            .get_mut(group)
            .and_then(Vec::pop)
            .map(drop)
            .ok_or_else(|| format!("Nothing holds a reference on '{group}'."))
    }

    /// Unload the group, which waits for its references.
    pub fn unload(&mut self, group: &str) -> Result<(), String> {
        self.banks.unload(self.bank(group)?).map_err(message)?;
        self.failures.remove(group);
        Ok(())
    }

    pub fn set_limit(&self, bytes: u64) -> Result<(), String> {
        self.banks
            .memory()
            .set_limit(Some(AudioMemoryCategory::Samples), bytes)
            .map_err(message)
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
        self.failures
            .values()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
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
