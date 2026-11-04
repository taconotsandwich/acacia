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
    /// Start reading the bus's spectrum into the inspection; a tap already
    /// running there is replaced.
    #[cfg(feature = "analysis")]
    StartSpectrum {
        bus: BusId,
        options: crate::SpectrumOptions,
    },
    #[cfg(feature = "analysis")]
    StopSpectrum {
        bus: BusId,
    },
    /// Start reading the bus's loudness into the inspection; a tap already
    /// running there is replaced.
    StartLoudness {
        bus: BusId,
    },
    StopLoudness {
        bus: BusId,
    },
    /// Measure the running tap's loudness from now on.
    ResetLoudness {
        bus: BusId,
    },
}

impl MixLiveEdit {
    pub(super) fn apply(
        &self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::BusHdr { bus, config } => context.audio.set_bus_hdr(*bus, *config)?,
            #[cfg(feature = "analysis")]
            Self::StartSpectrum { bus, options } => context.mixer.start_spectrum(*bus, options)?,
            #[cfg(feature = "analysis")]
            Self::StopSpectrum { bus } => context.mixer.stop_spectrum(*bus)?,
            Self::StartLoudness { bus } => context.mixer.start_loudness(*bus)?,
            Self::StopLoudness { bus } => context.mixer.stop_loudness(*bus)?,
            Self::ResetLoudness { bus } => context.mixer.reset_loudness(*bus)?,
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}
