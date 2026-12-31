//! Which asset a language document means, and the switch between languages.

use std::sync::Arc;

use acacia_audio_clock::ports::ControlHost;
use acacia_core::AssetId;

use super::{AudioBank, AudioBankAsset, AudioBankLease, AudioBanks, Registry, invalid, validate_name};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_event_model::engine::language_variants_definition;
use acacia_audio_event_model::schema::AudioLanguageVariants;

impl<H: ControlHost> AudioBankAsset<H> {
    /// What this asset means in `language`, when it is a language document.
    pub(super) fn language_reference(&self, language: Option<&str>) -> Option<&str> {
        match self {
            Self::LanguageVariants(_, document) => Some(language_variants_definition(document).reference_for(language)),
            _ => None,
        }
    }
}

impl<H: ControlHost> AudioBanks<H> {
    /// The language documents resolve to. With none selected they resolve to
    /// their `reference`.
    pub fn language(&self) -> Option<String> {
        self.lock().language.clone()
    }

    pub(super) fn switch(&self, language: &str) -> Result<DspBuffer<Arc<AudioBankLease<H>>>, AudioError> {
        validate_name(language)?;
        let mut registry = self.lock();
        let documents = registry.remaining_documents();
        let targets = || {
            documents
                .iter()
                .map(|document| language_variants_definition(document).reference_for(Some(language)))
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

impl<H: ControlHost> Registry<H> {
    /// What `asset` means in the current language, when it is a language document.
    pub(super) fn language_target(&self, asset: AssetId) -> Option<Result<(AssetId, Option<AudioBank>), AudioError>> {
        let target = self.assets[asset.value().as_bytes()]
            .value
            .language_reference(self.language.as_deref())?;
        Some(self.resident_reference(target))
    }

    fn resident_reference(&self, reference: &str) -> Result<(AssetId, Option<AudioBank>), AudioError> {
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
                    if resident.owners.iter().any(|(id, _)| !self.banks[id].unloading) =>
                {
                    Some(Arc::clone(document))
                }
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/language.rs"]
pub(crate) mod tests;
