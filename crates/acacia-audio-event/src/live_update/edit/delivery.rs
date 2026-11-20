use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use acacia_audio_core::AudioError;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeliveryLiveEdit {
    SetLanguage { language: String },
}

impl DeliveryLiveEdit {
    pub(super) fn apply(
        &self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::SetLanguage { language } => context.audio.set_language(language)?,
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
