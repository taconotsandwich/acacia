use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveEditResult, unavailable};
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::schema::hdr::AudioHdrConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum MixLiveEdit {
    BusHdr {
        bus: AudioBusId,
        config: Option<AudioHdrConfig>,
    },
    /// Start reading the bus's spectrum into the inspection; a tap already
    /// running there is replaced.
    #[cfg(feature = "analysis")]
    StartSpectrum {
        bus: AudioBusId,
        options: acacia_audio_analysis::AudioSpectrumOptions,
    },
    #[cfg(feature = "analysis")]
    StopSpectrum {
        bus: AudioBusId,
    },
    /// Start reading the bus's loudness into the inspection; a tap already
    /// running there is replaced.
    StartLoudness {
        bus: AudioBusId,
    },
    StopLoudness {
        bus: AudioBusId,
    },
    /// Measure the running tap's loudness from now on.
    ResetLoudness {
        bus: AudioBusId,
    },
    /// Start capturing the game's commands, in a game that keeps captures.
    StartCapture,
    /// Close the running capture and keep its log.
    StopCapture,
}

impl MixLiveEdit {
    pub(super) fn apply(&self, context: &mut AudioLiveContext<'_>) -> Result<AudioLiveEditResult, AudioError> {
        match self {
            Self::BusHdr { bus, config } => context.audio.set_bus_hdr(*bus, *config)?,
            #[cfg(feature = "analysis")]
            Self::StartSpectrum { bus, options } => context.mixer.start_spectrum(*bus, options)?,
            #[cfg(feature = "analysis")]
            Self::StopSpectrum { bus } => context.mixer.stop_spectrum(*bus)?,
            Self::StartLoudness { bus } => context.mixer.start_loudness(*bus)?,
            Self::StopLoudness { bus } => context.mixer.stop_loudness(*bus)?,
            Self::ResetLoudness { bus } => context.mixer.reset_loudness(*bus)?,
            Self::StartCapture => {
                let audio: &AudioState = context.audio;
                let host = context.capture.as_deref_mut();
                host.ok_or_else(no_capture_host)?.start(audio)?
            }
            Self::StopCapture => {
                let host = context.capture.as_deref_mut();
                host.ok_or_else(no_capture_host)?.stop()?
            }
        }
        Ok(AudioLiveEditResult::Accepted)
    }
}

fn no_capture_host() -> AudioError {
    unavailable("this game keeps no captures")
}
