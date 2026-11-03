use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use crate::{AudioError, AudioOwnerId};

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
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
