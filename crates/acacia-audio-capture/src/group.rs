use super::RecordedPlayback;
use super::graph_replay::ReplayContext;
use super::source::BorrowedPlayback;
use acacia_audio_capture_api::RecordedGroupGate;
use acacia_audio_core::{AudioError, SpeakerLayout};
use acacia_audio_mixer::AudioCommand;
use acacia_audio_mixer::command::VoiceGroupStorageInternal;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVoiceGroup<V = Vec<RecordedPlayback>> {
    pub voices: V,
    pub gate: RecordedGroupGate,
}

pub(super) type BorrowedGroup<'a> = RecordedVoiceGroup<BorrowedVoices<'a>>;

pub(super) struct BorrowedVoices<'a>(&'a [Option<AudioCommand>]);

impl Serialize for BorrowedVoices<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for command in self.0 {
            let voice = command
                .as_ref()
                .and_then(BorrowedPlayback::capture)
                .ok_or_else(|| serde::ser::Error::custom("group voice cannot be captured"))?;
            sequence.serialize_element(&voice)?;
        }
        sequence.end()
    }
}

impl<'a> BorrowedGroup<'a> {
    test_access! {
        pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
            let AudioCommand::PlayGroup(group) = command else {
                return None;
            };
            if group.commands.is_empty() || group.commands.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES {
                return None;
            }
            for command in &group.commands {
                BorrowedPlayback::capture(command.as_ref()?)?;
            }
            Some(Self {
                voices: BorrowedVoices(&group.commands),
                gate: group.start.recorded(),
            })
        }
    }
}

impl RecordedVoiceGroup {
    test_access! {
        pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
            if self.voices.is_empty() || self.voices.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES {
                return Err(super::replay::invalid("invalid recorded voice group size"));
            }
            // Check the gate without allocating producers or touching mixer state.
            acacia_audio_voice::voice::group::GroupStart::validate_gate(self.gate)?;
            for voice in &self.voices {
                voice.validate(rate)?;
            }
            Ok(())
        }
    }

    pub(super) fn prepare(
        self,
        layout: &SpeakerLayout,
        rate: u32,
        context: &mut ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        self.validate(rate)?;
        let storage = acacia_audio_mixer::command::VoiceGroup::reserve(
            self.voices.len(),
            &context.graphs.memory,
        )?;
        let mut commands = Vec::with_capacity(self.voices.len());
        for voice in self.voices {
            commands.push(Some(voice.prepare(layout, rate, context)?));
        }
        Ok(AudioCommand::PlayGroup(
            acacia_audio_mixer::command::VoiceGroup {
                commands: commands.into_boxed_slice(),
                _storage: storage,
                start: Arc::new(acacia_audio_voice::voice::group::GroupStart::replay(
                    self.gate,
                    &context.graphs.memory,
                )?),
            },
        ))
    }
}
