use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use super::{AudioBankAsset, AudioBankLease, AudioBanks, invalid};
use crate::AudioError;

impl AudioBankAsset {
    pub(super) fn references(&self) -> Vec<&str> {
        match self {
            Self::Event(_, event) => event.asset_references(),
            Self::SourceGraph(_, graph) => graph.asset_references(),
            Self::Clip(..) | Self::Snapshot(..) => Vec::new(),
        }
    }
}

impl AudioBanks {
    pub(crate) fn retain_references(
        &self,
        references: Vec<&str>,
        inherited: &[Arc<AudioBankLease>],
    ) -> Result<Vec<Arc<AudioBankLease>>, AudioError> {
        let mut registry = self.lock();
        let mut pending: Vec<String> = references.into_iter().map(str::to_owned).collect();
        let mut assets = HashSet::new();
        let mut banks = BTreeSet::new();
        while let Some(reference) = pending.pop() {
            let Some(resolved) = registry.reference(&reference) else {
                continue;
            };
            let (asset, explicit_bank) = resolved?;
            let resident = &registry.assets[asset.uuid().as_bytes()];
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
                                .find(|id| banks.contains(id))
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
            banks.insert(id);
            if assets.insert(asset) {
                pending.extend(resident.value.references().into_iter().map(str::to_owned));
            }
        }
        // Validate the entire dependency closure before incrementing anything.
        // Failure cannot leak leases or drop a lease while holding this lock.
        for id in &banks {
            if inherited.iter().any(|lease| lease.bank() == *id) {
                continue;
            }
            let bank = registry.bank(*id)?;
            if bank.unloading {
                return Err(invalid("bank unload is pending"));
            }
            if bank.residency_leases == u32::MAX {
                return Err(invalid("bank residency lease capacity exhausted"));
            }
        }
        let mut leases = Vec::with_capacity(banks.len());
        for id in banks {
            if let Some(lease) = inherited.iter().find(|lease| lease.bank() == id) {
                leases.push(Arc::clone(lease));
            } else {
                registry
                    .banks
                    .get_mut(&id)
                    .expect("validated bank")
                    .residency_leases += 1;
                leases.push(Arc::new(AudioBankLease {
                    banks: self.clone(),
                    id,
                }));
            }
        }
        Ok(leases)
    }
}
