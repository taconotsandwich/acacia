use super::{AudioBankInfo, AudioBanks};
use crate::AudioBankAssetInspection;

impl AudioBanks {
    pub(crate) fn inspect(&self) -> (Vec<AudioBankInfo>, Vec<AudioBankAssetInspection>) {
        let registry = self.lock();
        let mut banks = Vec::with_capacity(registry.banks.len());
        let mut assets = Vec::new();
        for (&id, bank) in registry.banks.iter() {
            banks.push(bank.info(id));
            for (name, entry) in bank.entries.iter() {
                assets.push(AudioBankAssetInspection {
                    bank: id,
                    id: entry.id,
                    name: name.clone(),
                    kind: registry.assets[entry.id.uuid().as_bytes()].value.kind(),
                    reference: format!("bank:{}/{}", id.0, name),
                });
            }
        }
        (banks, assets)
    }
}
