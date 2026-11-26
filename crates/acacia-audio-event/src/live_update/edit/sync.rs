use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use crate::AudioOwnerId;
use acacia_audio_core::AudioError;
use acacia_audio_event_model::schema::AudioStateGroup;
use acacia_audio_mixer::event::bus_bindings::AudioBusBindings;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum SyncLiveEdit {
    OwnerParameter {
        owner: AudioOwnerId,
        name: String,
        value: f32,
    },
    ClearOwnerParameter {
        owner: AudioOwnerId,
        name: String,
    },
    RegisterStateGroup {
        group: AudioStateGroup,
    },
    UnregisterStateGroup {
        group: String,
    },
    SetState {
        group: String,
        state: String,
    },
    SetBusBindings {
        bindings: AudioBusBindings,
    },
}

impl SyncLiveEdit {
    pub(super) fn apply(
        &self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::OwnerParameter { owner, name, value } => {
                context
                    .events()?
                    .set_owner_parameter(*owner, name, *value)?;
            }
            Self::ClearOwnerParameter { owner, name } => {
                context.events()?.clear_owner_parameter(*owner, name)?;
            }
            Self::RegisterStateGroup { group } => {
                context
                    .events()?
                    .register_audio_state_group(group.clone())?;
            }
            Self::UnregisterStateGroup { group } => {
                context.events()?.unregister_audio_state_group(group)?;
            }
            Self::SetState { group, state } => {
                context.events()?.set_audio_state(group, state)?;
            }
            Self::SetBusBindings { bindings } => {
                context.events()?.set_audio_bus_bindings(bindings.clone())?;
            }
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
