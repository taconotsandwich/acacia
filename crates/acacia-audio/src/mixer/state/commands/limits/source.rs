use super::*;

impl MixerEngine {
    /// Source shape checks: tape speed, generators, loop regions, stream
    /// pairs and source rates.
    pub(super) fn command_source_exceeds_limits(&self, command: &AudioCommand) -> bool {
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
}
