use super::*;

impl MixerEngine {
    pub(super) fn command_exceeds_render_limits(&self, command: &AudioCommand) -> bool {
        if let AudioCommand::TransitionGroup(group) = command {
            return group.rate != self.output_sample_rate
                || group.voices.is_empty()
                || group.voices.len() > crate::command::MAX_GROUP_VOICES
                || group.old.len() > crate::command::MAX_GROUP_VOICES
                || group.voices.iter().any(|voice| {
                    voice.as_ref().is_none_or(|voice| {
                        voice.clip_sample_rate == 0
                            || voice.clip_channels == 0
                            || voice.clip_channels > self.render_limits.max_source_channels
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
}
