use std::sync::Arc;

use super::AudioEventDefinition;
use crate::{AudioBankLease, AudioBanks, AudioError};

/// Acquire the complete bank dependency closure before concurrency admission.
pub(super) fn retain(
    banks: &AudioBanks,
    definition: &AudioEventDefinition,
    inherited: &[Arc<AudioBankLease>],
) -> Result<crate::memory::buffer::DspBuffer<Arc<AudioBankLease>>, AudioError> {
    banks.retain_references(definition.asset_references(), inherited)
}
