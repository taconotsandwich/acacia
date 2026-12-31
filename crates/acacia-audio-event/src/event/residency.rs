use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::engine::AssetReferences;
use std::sync::Arc;

use acacia_audio_core::AudioError;
use acacia_audio_device::{AudioBankLease, AudioBanks};
use acacia_audio_event_model::AudioEventDefinition;

/// Acquire the complete bank dependency closure before concurrency admission.
pub(super) fn retain(
    banks: &AudioBanks,
    definition: &AudioEventDefinition,
    inherited: &[Arc<AudioBankLease>],
) -> Result<acacia_audio_core::memory::buffer::DspBuffer<Arc<AudioBankLease>>, AudioError> {
    banks.retain_references(definition.asset_references(), inherited)
}
