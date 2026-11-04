use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use crate::{AudioError, AudioObjectConfig, SecondaryOutputConfig};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum OutputLiveEdit {
    OpenSecondary { config: SecondaryOutputConfig },
    CloseSecondary { name: String },
    SecondaryVolume { name: String, volume_db: f32 },
    SetObjects { config: AudioObjectConfig },
    ClearObjects,
}

impl OutputLiveEdit {
    pub(super) fn apply(
        &self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::OpenSecondary { config } => {
                context.audio.open_secondary_output(context.mixer, config)?;
            }
            Self::CloseSecondary { name } => {
                if !context.audio.close_secondary_output(name) {
                    return Err(AudioError::InvalidParameter {
                        name: "name",
                        reason: "no secondary output has this name",
                    });
                }
            }
            Self::SecondaryVolume { name, volume_db } => {
                context
                    .audio
                    .set_secondary_output_volume(name, *volume_db)?;
            }
            Self::SetObjects { config } => {
                context.audio.set_audio_objects(context.mixer, config)?;
            }
            Self::ClearObjects => context.audio.clear_audio_objects(),
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
