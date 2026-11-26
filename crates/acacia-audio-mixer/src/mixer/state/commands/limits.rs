use super::*;
use acacia_audio_core::PreparedResampleHistoryInternal;
use acacia_audio_source_graph::runtime::replacement::GraphVoiceInternal;
use acacia_audio_voice::voice::modulation::ModulatorInternal;

#[cfg(feature = "test-support")]
pub mod processing;
#[cfg(not(feature = "test-support"))]
mod processing;
#[cfg(feature = "test-support")]
pub mod source;
#[cfg(not(feature = "test-support"))]
mod source;

impl MixerEngine {
    pub(super) fn command_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        self.command_exceeds_spatial_limits(command)
            || self.command_exceeds_processing_limits(command)
            || self.command_group_exceeds_limits(command)
            || self.command_source_exceeds_limits(command)
    }

    /// Bus, listener, rotation and speaker layout checks.
    fn command_exceeds_spatial_limits(&self, command: &AudioCommand) -> bool {
        if let AudioCommand::SetBusPreset {
            modulators,
            retired_sends,
            ..
        } = command
        {
            return retired_sends.len() != self.graph.send_automation.len()
                || modulators
                    .iter()
                    .flatten()
                    .any(|modulator| modulator.validate_bus().is_err());
        }
        if let AudioCommand::SetVoiceReverbLevel { level, .. } = command {
            return !level.is_finite() || *level < 0.0;
        }
        if let AudioCommand::SetVoiceListenerOcclusions { occlusion, .. } = command {
            return occlusion
                .iter()
                .flatten()
                .any(|value| value.validate().is_err());
        }
        if let AudioCommand::SetVoiceListenerOcclusion {
            listener,
            occlusion,
            ..
        } = command
        {
            return *listener >= acacia_audio_spatial::MAX_LISTENERS
                || occlusion.is_some_and(|value| value.validate().is_err());
        }
        if let AudioCommand::UpdateVoice {
            source_rotation: Some(rotation),
            ..
        }
        | AudioCommand::SetVoicePosition {
            source_rotation: Some(rotation),
            ..
        } = command
            && acacia_audio_core::channels::ambisonics::normalize_rotation(*rotation).is_err()
        {
            return true;
        }
        if let AudioCommand::SetAmbisonicRotation { rotation, .. } = command {
            return acacia_audio_core::channels::ambisonics::normalize_rotation(*rotation).is_err();
        }
        if let AudioCommand::SetVoiceMixMatrix { voice_id, .. } = command
            && self
                .pending_voice(voice_id)
                .is_some_and(|voice| voice.ambisonic.is_some())
        {
            return true;
        }
        self.channel_layout_exceeds_render_limits(command)
    }

    /// Transition and start group shapes, with every grouped start checked.
    fn command_group_exceeds_limits(&self, command: &AudioCommand) -> bool {
        if let AudioCommand::TransitionGroup(group) = command {
            return group.rate != self.output_sample_rate
                || group.voices.is_empty()
                || group.voices.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES + 1
                || group.old.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES + 1
                || group.voices.iter().any(|voice| {
                    voice.as_ref().is_none_or(|voice| {
                        voice.ambisonic.as_ref().is_some_and(|value| {
                            voice.mix_input_channels() != 4
                                || value.output_channels() != self.render_limits.out_channels
                                || voice.mix_matrix.is_some()
                                || voice.spatializer.is_some()
                        }) || voice.clip_sample_rate == 0
                            || [voice.mix_matrix.as_ref(), voice.default_mix_matrix.as_ref()]
                                .into_iter()
                                .flatten()
                                .any(|matrix| {
                                    matrix.input_channels() != voice.mix_input_channels()
                                        || matrix.output_channels()
                                            != self.render_limits.out_channels
                                })
                            || voice.clip_channels == 0
                            || voice.clip_channels > self.render_limits.max_source_channels
                            || !voice
                                .resample_history
                                .supports(usize::from(voice.clip_channels))
                            || f64::from(voice.clip_sample_rate)
                                / f64::from(self.output_sample_rate)
                                > f64::from(self.render_limits.max_rate_ratio)
                    })
                });
        }
        if let AudioCommand::PlayGroup(group) = command {
            return group.commands.is_empty()
                || group.commands.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES
                || group.commands.iter().any(|command| match command {
                    Some(
                        command @ (AudioCommand::PlayVoice { .. }
                        | AudioCommand::PlayStream { .. }
                        | AudioCommand::PlayGranular { .. }
                        | AudioCommand::PlayMidi { .. }
                        | AudioCommand::PlaySourceGraph { .. }
                        | AudioCommand::PlayOscillator { .. }),
                    ) => self.command_exceeds_render_limits(command),
                    _ => true,
                });
        }
        false
    }

    /// The voice `voice_id` names, playing or scheduled.
    fn voice_or_scheduled(&self, voice_id: &VoiceId) -> Option<&ActiveVoice> {
        self.active_voices.get(voice_id).or_else(|| {
            self.scheduled_voices
                .slots()
                .iter()
                .flatten()
                .find(|scheduled| scheduled.voice.id == *voice_id)
                .map(|scheduled| &scheduled.voice)
        })
    }

    /// The voice `voice_id` names, playing, scheduled or held by a pending
    /// transition.
    fn pending_voice(&self, voice_id: &VoiceId) -> Option<&ActiveVoice> {
        self.voice_or_scheduled(voice_id).or_else(|| {
            self.transitions
                .iter()
                .flatten()
                .flat_map(|group| group.voices.iter().flatten())
                .find(|voice| voice.id == *voice_id)
        })
    }

    /// Speaker layout checks for a start or a live mix matrix: soundfield
    /// decoding, resampler history width and mix matrix shapes.
    fn channel_layout_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        let prepared = match command {
            AudioCommand::PlayVoice {
                start,
                clip_channels,
                ..
            } => Some((start, usize::from(*clip_channels))),
            AudioCommand::PlayStream { start, stream, .. } => {
                Some((start, usize::from(stream.monitor().channels())))
            }
            AudioCommand::PlaySourceGraph { start, graph, .. } => Some((start, graph.channels())),
            AudioCommand::PlayGranular { start, .. } | AudioCommand::PlayMidi { start, .. } => {
                Some((start, 2))
            }
            AudioCommand::PlayOscillator { start, .. } => Some((start, 1)),
            _ => None,
        };
        if prepared.is_some_and(|(start, channels)| {
            start.ambisonic.as_ref().is_some_and(|value| {
                channels != 4
                    || value.output_channels() != self.render_limits.out_channels
                    || start.mix_matrix.is_some()
                    || start.spatializer.is_some()
            })
        }) {
            return true;
        }
        let history = match command {
            AudioCommand::PlayVoice {
                start,
                clip_channels,
                ..
            } => Some((&start.resample_history, usize::from(*clip_channels))),
            AudioCommand::PlayStream { start, stream, .. } => Some((
                &start.resample_history,
                usize::from(stream.monitor().channels()),
            )),
            _ => None,
        };
        if history.is_some_and(|(history, channels)| !history.supports(channels)) {
            return true;
        }
        let matrix = match command {
            AudioCommand::SetVoiceMixMatrix { voice_id, matrix } => self
                .pending_voice(voice_id)
                .map(|voice| ([matrix.as_ref(), None], voice.mix_input_channels())),
            AudioCommand::PlayVoice {
                start,
                clip_channels,
                ..
            } => Some((
                [start.mix_matrix.as_ref(), start.default_mix_matrix.as_ref()],
                usize::from(*clip_channels),
            )),
            AudioCommand::PlayStream { start, stream, .. } => Some((
                [start.mix_matrix.as_ref(), start.default_mix_matrix.as_ref()],
                usize::from(stream.monitor().channels()),
            )),
            AudioCommand::PlayOscillator { start, .. } => Some((
                [start.mix_matrix.as_ref(), start.default_mix_matrix.as_ref()],
                1,
            )),
            AudioCommand::PlayGranular { start, .. } | AudioCommand::PlayMidi { start, .. } => {
                Some((
                    [start.mix_matrix.as_ref(), start.default_mix_matrix.as_ref()],
                    2,
                ))
            }
            AudioCommand::PlaySourceGraph { start, graph, .. } => Some((
                [start.mix_matrix.as_ref(), start.default_mix_matrix.as_ref()],
                graph.channels(),
            )),
            _ => None,
        };
        matrix.is_some_and(|(matrix, channels)| {
            matrix.into_iter().flatten().any(|matrix| {
                matrix.input_channels() != channels
                    || matrix.output_channels() != self.render_limits.out_channels
            })
        })
    }
}
