use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use acacia_audio_core::AudioError;
use acacia_audio_spatial::schema::AudioReflectSettings;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReflectLiveEdit {
    Settings { settings: AudioReflectSettings },
}

impl ReflectLiveEdit {
    pub(super) fn apply(
        &self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::Settings { settings } => context.audio.set_reflection_settings(*settings)?,
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
