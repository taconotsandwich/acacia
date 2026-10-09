use super::*;

impl MixerEngine {
    pub(super) fn command_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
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
            return *listener >= crate::MAX_LISTENERS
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
            && crate::channels::ambisonics::normalize_rotation(*rotation).is_err()
        {
            return true;
        }
        if let AudioCommand::SetAmbisonicRotation { rotation, .. } = command {
            return crate::channels::ambisonics::normalize_rotation(*rotation).is_err();
        }
        if let AudioCommand::SetVoiceMixMatrix { voice_id, .. } = command
            && self
                .pending_voice(voice_id)
                .is_some_and(|voice| voice.ambisonic.is_some())
        {
            return true;
        }
        if self.channel_layout_exceeds_render_limits(command) {
            return true;
        }
        if let AudioCommand::SetAutomation {
            target,
            curve,
            prepared,
        } = command
        {
            return self.automation_exceeds_render_limits(*target, curve, prepared.as_deref());
        }
        if self.time_stretch_exceeds_render_limits(command)
            || self.modulation_exceeds_render_limits(command)
        {
            return true;
        }
        if let AudioCommand::TransitionGroup(group) = command {
            return group.rate != self.output_sample_rate
                || group.voices.is_empty()
                || group.voices.len() > crate::command::MAX_GROUP_VOICES + 1
                || group.old.len() > crate::command::MAX_GROUP_VOICES + 1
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
                || group.commands.len() > crate::command::MAX_GROUP_VOICES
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
        let modulators = match command {
            AudioCommand::PlayVoice { start, .. }
            | AudioCommand::PlayStream { start, .. }
            | AudioCommand::PlayGranular { start, .. }
            | AudioCommand::PlayMidi { start, .. }
            | AudioCommand::PlaySourceGraph { start, .. }
            | AudioCommand::PlayOscillator { start, .. } => Some(&start.modulators),
            AudioCommand::SetVoicePreset { modulators, .. } => Some(modulators),
            _ => None,
        };
        if modulators.is_some_and(|values| values.iter().flatten().any(|m| m.validate().is_err())) {
            return true;
        }
        if let AudioCommand::SetVoiceTapeSpeed { speed, ramp, .. } = command {
            return !speed.is_finite() || !(0.0..=1.0).contains(speed) || ramp.validate().is_err();
        }
        if let AudioCommand::PlayMidi { sampler, .. } | AudioCommand::ReplaceMidi { sampler, .. } =
            command
        {
            return sampler.sample_rate() != self.output_sample_rate;
        }
        if let AudioCommand::PlaySourceGraph { graph, .. } = command {
            return graph.sample_rate() != self.output_sample_rate || graph.control.is_some();
        }
        if let AudioCommand::ReplaceSourceGraph { replacement, .. } = command {
            return replacement.renderer.sample_rate() != self.output_sample_rate
                || replacement.renderer.control.is_some();
        }
        if let AudioCommand::SetGranular { options, .. } = command {
            return options.validate().is_err();
        }
        if let AudioCommand::SeekGranular {
            seconds,
            interpolation_seconds,
            ..
        } = command
        {
            return !seconds.is_finite()
                || *seconds < 0.0
                || !interpolation_seconds.is_finite()
                || !(0.0..=600.0).contains(interpolation_seconds);
        }
        if let AudioCommand::PlayOscillator { oscillator, .. }
        | AudioCommand::SetOscillator { oscillator, .. } = command
        {
            return oscillator.validate(self.output_sample_rate).is_err();
        }
        if let AudioCommand::PlayVoice {
            start,
            clip_data,
            clip_channels,
            ..
        } = command
            && let Some(region) = &start.loop_region
            && (*clip_channels == 0
                || region.start >= region.end
                || region.end > (clip_data.len() / usize::from(*clip_channels)) as u64)
        {
            return true;
        }
        let stream_shape = match command {
            AudioCommand::PlayStream {
                stream,
                release,
                start,
                ..
            } => Some((stream, release.as_ref(), start.loop_region.as_ref())),
            AudioCommand::ReplaceStream {
                stream,
                release,
                loop_region,
                ..
            } => Some((stream, release.as_ref(), loop_region.as_ref())),
            _ => None,
        };
        if let Some((stream, release, loop_region)) = stream_shape {
            let stream = stream.monitor();
            let release = release.map(|release| release.monitor());
            if let AudioCommand::ReplaceStream { voice_id, .. } = command
                && self
                    .voice_or_scheduled(voice_id)
                    .is_some_and(|voice| voice.clip_channels != stream.channels())
            {
                return true;
            }
            if release.is_some_and(|release| {
                release.sample_rate() != stream.sample_rate()
                    || release.channels() != stream.channels()
                    || loop_region.is_none()
            }) {
                return true;
            }
            if loop_region.is_some_and(|region| {
                region.start >= region.end
                    || region.end > u64::MAX / u64::from(stream.channels().max(1))
            }) {
                return true;
            }
        }
        let (sample_rate, channels) = match command {
            AudioCommand::PlayVoice {
                clip_data,
                clip_sample_rate,
                clip_channels,
                ..
            } => {
                if *clip_channels != 0 && clip_data.len() % usize::from(*clip_channels) != 0 {
                    return true;
                }
                (*clip_sample_rate, *clip_channels)
            }
            AudioCommand::PlayStream { stream, .. }
            | AudioCommand::ReplaceStream { stream, .. } => {
                let stream = stream.monitor();
                (stream.sample_rate(), stream.channels())
            }
            _ => return false,
        };
        if sample_rate == 0 || channels == 0 || channels > self.render_limits.max_source_channels {
            return true;
        }
        sample_rate as f64 / self.output_sample_rate as f64
            > f64::from(self.render_limits.max_rate_ratio)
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

    /// A curve must fit its target. A transposition curve on a voice without
    /// tempo processing carries the processor, prepared for the source it
    /// reads; any other curve carries none.
    fn automation_exceeds_render_limits(
        &self,
        target: crate::ClockAutomationTarget,
        curve: &crate::AutomationCurve,
        prepared: Option<&crate::voice::time_stretch::PreparedTimeStretch>,
    ) -> bool {
        if target.validate(curve).is_err() {
            return true;
        }
        let crate::ClockAutomationTarget::VoiceTransposition(id) = target else {
            return prepared.is_some();
        };
        self.transposition_preparation_exceeds_limits(&id, curve.bounds().is_some(), prepared)
    }

    /// A modulator edit that transposes a voice without tempo processing
    /// carries the processor, prepared for the source it reads; any other
    /// edit carries none.
    fn modulation_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        match command {
            AudioCommand::SetVoiceModulator {
                voice_id,
                slot,
                modulator,
                initial_control,
                prepared,
            } => {
                if *slot >= crate::MAX_MODULATORS
                    || modulator.is_some_and(|m| m.validate().is_err())
                    || initial_control.is_some_and(|action| {
                        modulator.is_none_or(|value| action.validate(value).is_err())
                    })
                {
                    return true;
                }
                if modulator.is_some_and(|m| m.transposes()) {
                    self.transposition_preparation_exceeds_limits(
                        voice_id,
                        true,
                        prepared.as_deref(),
                    )
                } else {
                    prepared.is_some()
                }
            }
            AudioCommand::SetVoicePreset {
                voice_id,
                modulators,
                time_stretch,
                ..
            } => {
                if modulators.iter().flatten().any(|m| m.transposes()) {
                    self.transposition_preparation_exceeds_limits(
                        voice_id,
                        true,
                        time_stretch.as_deref(),
                    )
                } else {
                    time_stretch.is_some()
                }
            }
            _ => false,
        }
    }

    /// Transposition needs a clip or PCM stream voice. A voice without tempo
    /// processing takes the prepared processor when `required`; one with it
    /// takes none.
    fn transposition_preparation_exceeds_limits(
        &self,
        id: &VoiceId,
        required: bool,
        prepared: Option<&crate::voice::time_stretch::PreparedTimeStretch>,
    ) -> bool {
        let Some(voice) = self.pending_voice(id) else {
            return false;
        };
        if !matches!(
            voice.sample_source,
            VoiceSampleSource::Buffer(_) | VoiceSampleSource::Stream(_)
        ) {
            return true;
        }
        prepared.map_or_else(
            || required && voice.time_stretch.is_none(),
            |processor| {
                voice.time_stretch.is_some()
                    || processor.options.validate().is_err()
                    || processor.channels != usize::from(voice.clip_channels)
                    || processor.sample_rate != voice.clip_sample_rate
            },
        )
    }

    /// Tempo processing a command carries must be valid and prepared for the
    /// source it will read.
    fn time_stretch_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        match command {
            AudioCommand::SetVoiceTimeStretch {
                voice_id,
                options,
                prepared,
            } => {
                if options.validate().is_err() {
                    return true;
                }
                let Some(voice) = self.pending_voice(voice_id) else {
                    return false;
                };
                if !matches!(
                    voice.sample_source,
                    VoiceSampleSource::Buffer(_) | VoiceSampleSource::Stream(_)
                ) {
                    return true;
                }
                if let Some(processor) = &voice.time_stretch {
                    return options.quality != processor.options.quality || prepared.is_some();
                }
                prepared.as_ref().map_or(options.active(), |processor| {
                    processor.channels != usize::from(voice.clip_channels)
                        || processor.sample_rate != voice.clip_sample_rate
                        || processor.options != *options
                })
            }
            AudioCommand::PlayVoice {
                start,
                clip_channels,
                clip_sample_rate,
                ..
            } => start.time_stretch.as_ref().map_or_else(
                || start.modulators.iter().flatten().any(|m| m.transposes()),
                |processor| {
                    processor.options.validate().is_err()
                        || processor.channels != usize::from(*clip_channels)
                        || processor.sample_rate != *clip_sample_rate
                },
            ),
            AudioCommand::PlayStream { start, stream, .. } => {
                let stream = stream.monitor();
                start.time_stretch.as_ref().map_or_else(
                    || start.modulators.iter().flatten().any(|m| m.transposes()),
                    |processor| {
                        processor.options.validate().is_err()
                            || processor.channels != usize::from(stream.channels())
                            || processor.sample_rate != stream.sample_rate()
                    },
                )
            }
            AudioCommand::ReplaceStream {
                voice_id, stream, ..
            } => {
                let stream = stream.monitor();
                self.voice_or_scheduled(voice_id)
                    .and_then(|voice| voice.time_stretch.as_ref())
                    .is_some_and(|processor| {
                        processor.channels != usize::from(stream.channels())
                            || processor.sample_rate != stream.sample_rate()
                    })
            }
            AudioCommand::PlayGranular { start, .. }
            | AudioCommand::PlayMidi { start, .. }
            | AudioCommand::PlaySourceGraph { start, .. }
            | AudioCommand::PlayOscillator { start, .. } => {
                start.time_stretch.is_some()
                    || start.modulators.iter().flatten().any(|m| m.transposes())
            }
            _ => false,
        }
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
