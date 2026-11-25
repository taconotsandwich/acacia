use super::*;

impl RecordedPlayback {
    test_access! {
        pub(in super::super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
            if self
                .start
                .virtualization
                .volume_threshold_db
                .is_some_and(|db| !db.is_finite())
            {
                return Err(super::super::replay::invalid(
                    "non-finite virtual threshold",
                ));
            }
            match &self.source {
                RecordedSource::Midi { sampler } => sampler.validate(rate)?,
                RecordedSource::Stream { stream, release } => {
                    stream.validate()?;
                    if let Some(release) = release {
                        release.validate()?;
                    }
                }
                RecordedSource::Graph { graph, replacement } => {
                    graph.validate(rate)?;
                    if let Some(replacement) = replacement {
                        replacement.validate(graph, rate)?;
                    }
                }
                RecordedSource::Buffer {
                    samples,
                    sample_rate,
                    channels,
                    ..
                } => validate_pcm(samples, *sample_rate, *channels)?,
                RecordedSource::Oscillator { options } => options.validate(rate)?,
                RecordedSource::Granular {
                    samples,
                    sample_rate,
                    channels,
                    options,
                } => {
                    validate_samples(samples, *sample_rate, *channels)?;
                    options.validate()?;
                    if *channels > 2 {
                        return Err(super::super::replay::invalid(
                            "granular source must be mono or stereo",
                        ));
                    }
                }
            }
            if let Some(stretch) = &self.start.time_stretch {
                stretch.validate()?;
            }
            if let Some(spatializer) = &self.start.spatializer {
                spatializer.validate()?;
            }
            self.start.effects.validate()?;
            if let Some(at) = &self.start.start_at {
                at.validate()?;
            }
            if let Some((options, rotation)) = self.start.ambisonic {
                options.validate()?;
                acacia_audio_core::channels::ambisonics::normalize_rotation(rotation)?;
            }
            if !self.start.volume.is_finite()
                || !self.start.pan.is_finite()
                || !self.start.playback_rate.is_finite()
                || !self.start.fade_in.seconds.is_finite()
                || self.start.fade_in.seconds < 0.0
            {
                return Err(super::super::replay::invalid(
                    "invalid recorded voice start",
                ));
            }
            for modulator in self.start.modulators.iter().flatten() {
                modulator.validate()?;
            }
            Ok(())
        }
    }

    pub(in super::super) fn prepare(
        self,
        layout: &acacia_audio_core::SpeakerLayout,
        output_rate: u32,
        context: &mut super::super::graph_replay::ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        let voice_id = self.voice_id;
        let schedule = &mut context.schedule;
        Ok(match self.source {
            RecordedSource::Midi { sampler } => AudioCommand::PlayMidi {
                voice_id,
                sampler: sampler.prepare(output_rate, schedule, &context.graphs.memory)?,
                start: self
                    .start
                    .prepare(2, layout, schedule, &context.graphs.memory)?,
            },
            RecordedSource::Stream { stream, release } => {
                let channels = stream.channels;
                AudioCommand::PlayStream {
                    voice_id,
                    stream: context.streams.prepare(stream)?,
                    release: release
                        .map(|release| context.streams.prepare(release))
                        .transpose()?,
                    start: self.start.prepare(
                        channels,
                        layout,
                        schedule,
                        &context.graphs.memory,
                    )?,
                }
            }
            RecordedSource::Graph { graph, replacement } => {
                let renderer =
                    graph.prepare(output_rate, &mut context.graphs, &mut context.streams)?;
                let channels = renderer.channels() as u16;
                let mut graph =
                    acacia_audio_source_graph::runtime::replacement::GraphVoice::new(renderer)?;
                if let Some(replacement) = replacement {
                    let replacement = replacement.prepare(
                        output_rate,
                        &mut context.graphs,
                        &mut context.streams,
                    )?;
                    graph.replace(replacement).map_err(|_| {
                        super::super::replay::invalid("invalid recorded graph replacement")
                    })?;
                }
                AudioCommand::PlaySourceGraph {
                    voice_id,
                    graph,
                    start: self.start.prepare(
                        channels,
                        layout,
                        schedule,
                        &context.graphs.memory,
                    )?,
                }
            }
            RecordedSource::Buffer {
                source,
                samples,
                sample_rate,
                channels,
            } => {
                let clip = pcm::prepare(samples, sample_rate, channels, &context.graphs.memory)?;
                let acacia_audio_core::AudioClipData::Buffer(samples) = clip.data else {
                    unreachable!("prepared recorded PCM")
                };
                AudioCommand::PlayVoice {
                    voice_id,
                    source,
                    clip_data: samples,
                    clip_sample_rate: sample_rate,
                    clip_channels: channels,
                    start: self.start.prepare(
                        channels,
                        layout,
                        schedule,
                        &context.graphs.memory,
                    )?,
                }
            }
            RecordedSource::Oscillator { options } => {
                options.validate(output_rate)?;
                AudioCommand::PlayOscillator {
                    voice_id,
                    oscillator: options,
                    start: self
                        .start
                        .prepare(1, layout, schedule, &context.graphs.memory)?,
                }
            }
            RecordedSource::Granular {
                samples,
                sample_rate,
                channels,
                options,
            } => {
                validate_samples(&samples, sample_rate, channels)?;
                let clip = pcm::prepare(samples, sample_rate, channels, &context.graphs.memory)?;
                let granular = acacia_audio_voice::voice::granular::Granulator::new(
                    &clip,
                    options,
                    &context.graphs.memory,
                )?;
                AudioCommand::PlayGranular {
                    voice_id,
                    granular,
                    start: self
                        .start
                        .prepare(2, layout, schedule, &context.graphs.memory)?,
                }
            }
        })
    }
}
