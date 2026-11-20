use super::{AudioBankAssetKind, AudioBankInfo, AudioBanks, Registry};
use crate::AudioBankAssetInspection;

impl AudioBanks {}

impl Registry {
    fn assets_where(
        &self,
        keep: impl Fn(AudioBankAssetKind) -> bool,
    ) -> Vec<AudioBankAssetInspection> {
        let mut assets = Vec::new();
        for (&id, bank) in self.banks.iter() {
            for (name, entry) in bank.entries.iter() {
                let kind = self.assets[entry.id.uuid().as_bytes()].value.kind();
                if keep(kind) {
                    assets.push(AudioBankAssetInspection {
                        bank: id,
                        id: entry.id,
                        name: name.clone(),
                        kind,
                        reference: format!("bank:{}/{}", id.0, name),
                    });
                }
            }
        }
        assets
    }
}

pub trait AudioBanksInternal: Sized {
    /// Language documents are left out of the asset list: `inspect_language`
    /// lists them, and `AudioBankInfo::asset_count` counts them with the rest.
    fn inspect(&self) -> (Vec<AudioBankInfo>, Vec<AudioBankAssetInspection>);

    fn inspect_language(&self) -> (Option<String>, Vec<AudioBankAssetInspection>);
}

impl AudioBanksInternal for AudioBanks {
    /// Language documents are left out of the asset list: `inspect_language`
    /// lists them, and `AudioBankInfo::asset_count` counts them with the rest.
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
