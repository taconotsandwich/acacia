use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};

use super::super::graph_replay::ReplayContext;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer::command::MixCommand;
use acacia_audio_mixer::{AudioCommand, AudioHdrConfig};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Recorded {
    SetBusHdr {
        bus: AudioBusId,
        config: Option<AudioHdrConfig>,
    },
}
pub(super) type Borrowed<'a> = Recorded;

pub(super) fn capture(command: &MixCommand) -> Option<Borrowed<'_>> {
    Some(match *command {
        MixCommand::SetBusHdr { bus, config } => Recorded::SetBusHdr { bus, config },
    })
}

pub(super) fn kind(command: &MixCommand) -> &'static str {
    match command {
        MixCommand::SetBusHdr { .. } => "set_bus_hdr",
    }
}

impl Recorded {
    pub(super) fn prepare(
        self,
        _layout: &acacia_audio_core::AudioSpeakerLayout,
        _rate: u32,
        _context: &mut ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        Ok(AudioCommand::Mix(match self {
            Self::SetBusHdr { bus, config } => {
                if let Some(config) = &config {
                    config.validate()?;
                }
                MixCommand::SetBusHdr { bus, config }
            }
        }))
    }
}
