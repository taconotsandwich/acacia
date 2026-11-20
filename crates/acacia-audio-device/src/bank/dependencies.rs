use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::Arc;

use super::{AudioBankAsset, AudioBankLease, AudioBanks, Registry, invalid};
use acacia_audio_core::memory::{
    arc_storage_bytes, buffer::DspBuffer, table::Table, vector::DspVec,
};
use acacia_audio_core::{AudioError, AudioMemoryCategory};

impl AudioBankAsset {
    pub(super) fn references(&self) -> impl Iterator<Item = &str> {
        let event = match self {
            Self::Event(_, event) => Some(event),
            _ => None,
        };
        let graph = match self {
            Self::SourceGraph(_, graph) => Some(graph),
            _ => None,
        };
        event
            .into_iter()
            .flat_map(|event| event.asset_references())
            .chain(graph.into_iter().flat_map(|graph| graph.asset_references()))
    }
}

impl AudioBanks {
    /// A language document depends on what it means in the registry's language,
    /// not on every language it can mean.
    pub(super) fn retain_locked<'a>(
        &self,
        registry: &mut Registry,
        references: impl IntoIterator<Item = &'a str>,
        inherited: &[Arc<AudioBankLease>],
    ) -> Result<DspBuffer<Arc<AudioBankLease>>, AudioError> {
        let memory = registry.memory.clone();
        let mut pending = DspVec::default();
        enqueue(registry, &mut pending, references)?;
        let mut assets = Table::default();
        let mut banks = Table::default();
        let mut cursor = 0;
        while cursor < pending.len() {
            let (asset, explicit_bank) = pending[cursor];
            cursor += 1;
            let key = *asset.uuid().as_bytes();
            let resident = &registry.assets[&key];
            let id = explicit_bank
                .or_else(|| {
                    inherited
                        .iter()
                        .map(|lease| lease.bank())
                        .find(|id| resident.owners.contains_key(id))
                        .or_else(|| {
                            resident
                                .owners
                                .iter()
                                .map(|(&id, _)| id)
                                .find(|id| banks.contains_key(id))
                        })
                        .or_else(|| {
                            resident
                                .owners
                                .iter()
                                .map(|(&id, _)| id)
                                .find(|id| !registry.banks[id].unloading)
                        })
                })
                .ok_or_else(|| invalid("bank unload is pending"))?;
            if !banks.contains_key(&id) {
                banks
                    .prepare_insert(&id, &memory)?
                    .commit(std::iter::once((id, ())));
            }
            if !assets.contains_key(&key) {
                assets
                    .prepare_insert(&key, &memory)?
                    .commit(std::iter::once((key, ())));
                let language = resident
                    .value
                    .language_reference(registry.language.as_deref());
                enqueue(
                    registry,
                    &mut pending,
                    resident.value.references().chain(language),
                )?;
            }
        }
        drop(pending);
        drop(assets);
        for (&id, _) in banks.iter() {
            if inherited.iter().any(|lease| lease.bank() == id) {
                continue;
            }
            let bank = registry.bank(id)?;
            if bank.unloading {
                return Err(invalid("bank unload is pending"));
            }
            if bank.residency_leases == u32::MAX {
                return Err(invalid("bank residency lease capacity exhausted"));
            }
        }
        let mut selected = banks.iter();
        let mut charges = DspBuffer::try_from_fn(banks.len(), &memory, |_| {
            let (&id, _) = selected.next().expect("selected bank");
            if inherited.iter().any(|lease| lease.bank() == id) {
                Ok(None)
            } else {
                memory
                    .reserve(
                        AudioMemoryCategory::Dsp,
                        arc_storage_bytes::<AudioBankLease>() as u64,
                    )
                    .map(Some)
            }
        })?;
        let mut selected = banks.iter();
        // Reserve the output buffer before this closure runs. Every operation
        // after the first lease increment is infallible: dropping a partially
        // constructed lease here would try to lock this same registry again.
        DspBuffer::try_from_fn(banks.len(), &memory, |index| {
            let (&id, _) = selected.next().expect("selected bank");
            if let Some(lease) = inherited.iter().find(|lease| lease.bank() == id) {
                Ok(Arc::clone(lease))
            } else {
                let storage = charges[index].take().expect("admitted lease storage");
                registry
                    .banks
                    .get_mut(&id)
                    .expect("validated bank")
                    .residency_leases += 1;
                Ok(Arc::new(AudioBankLease {
                    banks: self.clone(),
                    id,
                    _storage: Some(storage),
                }))
            }
        })
    }
}

fn enqueue<'a>(
    registry: &Registry,
    pending: &mut DspVec<(acacia_core::AssetId, Option<super::AudioBankId>)>,
    references: impl IntoIterator<Item = &'a str>,
) -> Result<(), AudioError> {
    for reference in references {
        if let Some(resolved) = registry.reference(reference) {
            let resolved = resolved?;
            let index = pending.len();
            pending.try_insert_with(index, &registry.memory, || Ok(resolved))?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/banks/dependency_memory.rs"]
pub(crate) mod tests;

pub trait AudioBanksInternal: Sized {
    fn retain_references<'a>(
        &self,
        references: impl IntoIterator<Item = &'a str>,
        inherited: &[Arc<AudioBankLease>],
    ) -> Result<DspBuffer<Arc<AudioBankLease>>, AudioError>;
}

impl AudioBanksInternal for AudioBanks {
    fn retain_references<'a>(
        &self,
        references: impl IntoIterator<Item = &'a str>,
        inherited: &[Arc<AudioBankLease>],
    ) -> Result<DspBuffer<Arc<AudioBankLease>>, AudioError> {
        self.retain_locked(&mut self.lock(), references, inherited)
    }
}
