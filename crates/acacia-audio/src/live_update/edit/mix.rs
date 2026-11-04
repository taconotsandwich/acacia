use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult};
use crate::{AudioError, BusId, HdrConfig};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum MixLiveEdit {
    BusHdr {
        bus: BusId,
        config: Option<HdrConfig>,
    },
}

impl MixLiveEdit {
    pub(super) fn apply(
        &self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::BusHdr { bus, config } => context.audio.set_bus_hdr(*bus, *config)?,
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
