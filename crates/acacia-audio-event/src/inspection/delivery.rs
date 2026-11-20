use acacia_audio_device::bank::inspection::AudioBanksInternal as _;
use serde::{Deserialize, Serialize};

use crate::{AudioBankAssetInspection, AudioEvents, AudioMixer, AudioState, BeatClock};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryInspection {
    pub language: Option<String>,
    pub language_documents: Vec<AudioBankAssetInspection>,
}

pub(super) fn capture(
    audio: &AudioState,
    _mixer: &AudioMixer,
    _events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<DeliveryInspection> {
    let (language, language_documents) = audio.banks().inspect_language();
    (language.is_some() || !language_documents.is_empty()).then_some(DeliveryInspection {
        language,
        language_documents,
    })
}
