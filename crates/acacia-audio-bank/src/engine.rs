//! What the C ABI and the editor need of the banks. Games cannot name this module.

use std::sync::Arc;

use acacia_audio_clock::ports::ControlHost;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;

use crate::{AudioBank, AudioBankLoadOptions, AudioBanks, validate_name};

/// Copy encoded input only after checking room for the copy, then perform
/// the same bounded load as `AudioBanks::load_clip`. For borrowed network or
/// managed bytes.
pub fn load_clip_bytes<H: ControlHost>(
    banks: &AudioBanks<H>,
    id: AudioBank,
    name: &str,
    bytes: &[u8],
    options: AudioBankLoadOptions,
) -> Result<(), AudioError> {
    validate_name(name)?;
    let mut registry = banks.lock();
    registry.bank(id)?.can_insert(name)?;
    let initial = registry
        .memory
        .reserve(acacia_audio_core::AudioMemoryCategory::Samples, bytes.len() as u64)?;
    registry.load_clip(id, name, StreamSource::Bytes(Arc::from(bytes)), options, Some(initial))
}
