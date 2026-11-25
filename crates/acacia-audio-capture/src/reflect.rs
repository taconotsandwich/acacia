use acacia_audio_mixer::mixer::state::render::reflections::ReflectionStorageInternal;

use serde::{Deserialize, Serialize};

use super::super::graph_replay::ReplayContext;
use acacia_audio_mixer::AudioCommand;
use acacia_audio_mixer::command::ReflectCommand;

use acacia_audio_mixer::mixer::state::{ReflectionLimits, ReflectionStorage};

use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_spatial::spatial::paths::VoiceTap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Recorded {
    Prepare {
        limits: ReflectionLimits,
    },
    SetVoiceTaps {
        voice_id: VoiceId,
        taps: Vec<VoiceTap>,
    },
}
test_access! {

#[derive(Debug, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub(super) enum Borrowed<'a> {
    Prepare {
        limits: ReflectionLimits,
    },
    SetVoiceTaps {
        voice_id: VoiceId,
        taps: &'a [VoiceTap],
    },
}
}

test_access! {

pub(super) fn capture(command: &ReflectCommand) -> Option<Borrowed<'_>> {
    Some(match command {
        ReflectCommand::Prepare { storage } => Borrowed::Prepare {
            limits: storage.limits(),
        },
        ReflectCommand::SetVoiceTaps { voice_id, taps } => Borrowed::SetVoiceTaps {
            voice_id: *voice_id,
            taps,
        },
    })
}
}

pub(super) fn kind(command: &ReflectCommand) -> &'static str {
    match command {
        ReflectCommand::Prepare { .. } => "prepare_reflections",
        ReflectCommand::SetVoiceTaps { .. } => "set_voice_taps",
    }
}

impl Recorded {
    pub(super) fn prepare(
        self,
        _layout: &acacia_audio_core::SpeakerLayout,
        _rate: u32,
        context: &mut ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        Ok(AudioCommand::Reflect(match self {
            Self::Prepare { limits } => ReflectCommand::Prepare {
                storage: Box::new(ReflectionStorage::new(limits, &context.graphs.memory)?),
            },
            Self::SetVoiceTaps { voice_id, taps } => {
                taps.iter().try_for_each(VoiceTap::validate)?;
                ReflectCommand::SetVoiceTaps {
                    voice_id,
                    taps: taps.into_boxed_slice(),
                }
            }
        }))
    }
}
