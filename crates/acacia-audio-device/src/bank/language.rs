//! Which asset a language document means, and the switch between languages.

use std::sync::Arc;

use acacia_core::AssetId;

use super::{
    AudioBankAsset, AudioBankId, AudioBankLease, AudioBanks, Registry, invalid, validate_name,
};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_event_model::schema::AudioLanguageVariants;

impl AudioBankAsset {
    /// What this asset means in `language`, when it is a language document.
    pub(super) fn language_reference(&self, language: Option<&str>) -> Option<&str> {
        match self {
            Self::LanguageVariants(_, document) => Some(document.reference_for(language)),
            _ => None,
        }
    }
}

impl AudioBanks {
    /// The language documents resolve to. With none selected they resolve to
    /// their `reference`.
    pub fn language(&self) -> Option<String> {
        self.lock().language.clone()
    }
    test_access! {

        /// Select `language` if every resident document's asset in it is resident,
        /// and retain the banks holding them. On failure the selection stands. The
        /// caller drops the leases it held for the old language only after this
        /// returns, outside this lock, because dropping a lease takes the lock.
        pub(crate) fn switch_language(
            &self,
            language: &str,
        ) -> Result<DspBuffer<Arc<AudioBankLease>>, AudioError> {
            validate_name(language)?;
            let mut registry = self.lock();
            let documents = registry.remaining_documents();
            let targets = || {
                documents
                    .iter()
                    .map(|document| document.reference_for(Some(language)))
            };
            for target in targets() {
                registry.resident_reference(target)?;
            }
            let previous = registry.language.replace(language.to_owned());
            let retained = self.retain_locked(&mut registry, targets(), &[]);
            if retained.is_err() {
                registry.language = previous;
            }
            retained
        }
    }
}

impl Registry {
    /// What `asset` means in the current language, when it is a language document.
    pub(super) fn language_target(
        &self,
        asset: AssetId,
    ) -> Option<Result<(AssetId, Option<AudioBankId>), AudioError>> {
        let target = self.assets[asset.uuid().as_bytes()]
            .value
            .language_reference(self.language.as_deref())?;
        Some(self.resident_reference(target))
    }

    fn resident_reference(
        &self,
        reference: &str,
    ) -> Result<(AssetId, Option<AudioBankId>), AudioError> {
        self.reference(reference)
            .unwrap_or_else(|| Err(invalid("language asset is not resident")))
    }

    /// Documents with an owner that is not unloading. One whose banks are all
    /// leaving has no say in the next language, or an unload pending on the
    /// current language's bank could refuse the switch that completes it.
    fn remaining_documents(&self) -> Vec<Arc<AudioLanguageVariants>> {
        self.assets
            .values()
            .filter_map(|resident| match &resident.value {
                AudioBankAsset::LanguageVariants(_, document)
                    if resident
                        .owners
                        .iter()
                        .any(|(id, _)| !self.banks[id].unloading) =>
                {
                    Some(Arc::clone(document))
                }
                _ => None,
            })
            .collect()
    }
}
