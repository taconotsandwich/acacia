use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use acacia_audio_analysis::EnvelopeOptions;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::{
    schema::output::AudioObjectConfig, schema::output::SecondaryOutputConfig,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum OutputLiveEdit {
    OpenSecondary {
        config: SecondaryOutputConfig,
    },
    CloseSecondary {
        name: String,
    },
    SecondaryVolume {
        name: String,
        volume_db: f32,
    },
    SetObjects {
        config: AudioObjectConfig,
    },
    ClearObjects,
    StartHaptic {
        bus: String,
        device: u32,
        low_gain: f32,
        high_gain: f32,
        #[serde(default)]
        envelope: EnvelopeOptions,
    },
    StopHaptic {
        bus: String,
    },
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
            Self::StartHaptic {
                bus,
                device,
                low_gain,
                high_gain,
                envelope,
            } => {
                context.audio.start_haptic_bus(
                    context.mixer,
                    bus,
                    *device,
                    *low_gain,
                    *high_gain,
                    envelope,
                )?;
            }
            Self::StopHaptic { bus } => {
                if !context.audio.stop_haptic_bus(context.mixer, bus)? {
                    return Err(AudioError::InvalidParameter {
                        name: "bus",
                        reason: "no haptic row drives from this bus",
                    });
                }
            }
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
