use super::{AudioBankAssetKind, AudioBankInfo, AudioBanks, Registry};
use crate::AudioBankAssetInspection;

impl AudioBanks {
    /// Language documents and surface materials are left out of the asset list:
    /// its readers know the kinds that hold audio. `inspect_language` lists the
    /// documents, and `AudioBankInfo::asset_count` counts them all.
    pub(crate) fn inspect(&self) -> (Vec<AudioBankInfo>, Vec<AudioBankAssetInspection>) {
        let registry = self.lock();
        let banks = registry
            .banks
            .iter()
            .map(|(&id, bank)| bank.info(id))
            .collect();
        let assets = registry.assets_where(|kind| {
            !matches!(
                kind,
                AudioBankAssetKind::LanguageVariants | AudioBankAssetKind::SurfaceMaterial
            )
        });
        (banks, assets)
    }

    pub(crate) fn inspect_language(&self) -> (Option<String>, Vec<AudioBankAssetInspection>) {
        let registry = self.lock();
        let documents = registry.assets_where(|kind| kind == AudioBankAssetKind::LanguageVariants);
        (registry.language.clone(), documents)
    }
}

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
