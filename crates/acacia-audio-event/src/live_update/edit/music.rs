use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::event::AudioEventId;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum MusicLiveEdit {
    PostTrigger {
        event: AudioEventId,
        trigger: String,
    },
}

impl MusicLiveEdit {
    pub(super) fn apply(
        &self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::PostTrigger { event, trigger } => {
                context.events()?.post_trigger(*event, trigger)?;
            }
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
