use serde::{Deserialize, Serialize};

use crate::{AudioCommand, AudioError, VoiceStart};

mod pcm;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedTimeStretch<S = Vec<u8>> {
    pub options: crate::TimeStretchOptions,
    pub channels: u16,
    pub sample_rate: u32,
    pub snapshot: Option<S>,
}

pub(super) type BorrowedTimeStretch<'a> =
    RecordedTimeStretch<super::processor_snapshot::BorrowedSnapshot<'a>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVoiceStart<
    E = super::RecordedEffectChain,
    T = RecordedTimeStretch,
    S = super::RecordedSpatializers,
    M = crate::ChannelMixMatrix,
    P = crate::SpatialParams,
> {
    pub effects: E,
    pub ambisonic: Option<(crate::AmbisonicOptions, glam::Quat)>,
    pub mix_matrix: Option<M>,
    pub default_mix_matrix: Option<M>,
    pub time_stretch: Option<T>,
    pub ducking: crate::command::DuckingRamp,
    pub key_off: bool,
    pub preset_pending: bool,
    pub modulators: [Option<crate::Modulator>; crate::MAX_MODULATORS],
    pub sends: [Option<crate::VoiceSend>; crate::voice::routing::MAX_VOICE_SENDS],
    pub listeners: crate::ListenerSelection,
    pub bus: crate::BusId,
    pub priority: u8,
    pub protected: bool,
    #[serde(
        default,
        skip_serializing_if = "crate::event::VirtualSettings::is_default"
    )]
    pub virtualization: crate::event::VirtualSettings,
    pub evicted_voice: Option<crate::VoiceId>,
    pub start_at: Option<super::RecordedScheduledTime>,
    pub start_frame: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub fade_in: crate::Fade,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub spatial: Option<P>,
    pub spatializer: Option<S>,
}

impl<'a>
    RecordedVoiceStart<
        super::effects::BorrowedEffectChain<'a>,
        BorrowedTimeStretch<'a>,
        super::spatializers::BorrowedSpatializers<'a>,
        &'a crate::ChannelMixMatrix,
        &'a crate::PreparedSpatialParams,
    >
{
    fn capture(start: &'a VoiceStart) -> Option<Self> {
        let start_at = start
            .start_at
            .as_ref()
            .map(super::RecordedScheduledTime::from);
        Some(Self {
            spatializer: match &start.spatializer {
                Some(prepared) => Some(super::spatializers::BorrowedSpatializers::capture(
                    prepared,
                )?),
                None => None,
            },
            effects: super::effects::BorrowedEffectChain::capture(&start.effects)?,
            ambisonic: start
                .ambisonic
                .as_ref()
                .map(|prepared| (prepared.options, prepared.source_rotation)),
            mix_matrix: start.mix_matrix.as_deref(),
            default_mix_matrix: start.default_mix_matrix.as_deref(),
            time_stretch: start
                .time_stretch
                .as_ref()
                .map(|prepared| BorrowedTimeStretch::capture(prepared))
                .transpose()
                .ok()?,
            ducking: start.ducking,
            key_off: start.key_off,
            preset_pending: start.preset_pending,
            modulators: start.modulators,
            sends: start.sends,
            listeners: start.listeners,
            bus: start.bus,
            priority: start.priority,
            protected: start.protected,
            virtualization: start.virtualization,
            evicted_voice: start.evicted_voice,
            start_at,
            start_frame: start.start_frame,
            looping: start.looping,
            loop_region: start.loop_region.clone(),
            fade_in: start.fade_in,
            volume: start.volume,
            playback_rate: start.playback_rate,
            pan: start.pan,
            spatial: start.spatial.as_ref(),
        })
    }
}

impl RecordedVoiceStart {
    fn prepare(
        self,
        channels: u16,
        layout: &crate::SpeakerLayout,
        schedule: &mut crate::clock::deadline::ReplaySchedule,
        memory: &crate::AudioMemory,
    ) -> Result<VoiceStart, AudioError> {
        let ambisonic = self
            .ambisonic
            .map(|(options, rotation)| {
                let mut prepared = crate::PreparedAmbisonic::new(options, layout, memory)?;
                crate::channels::ambisonics::normalize_rotation(rotation)?;
                prepared.options = options;
                prepared.source_rotation = rotation;
                Ok::<_, AudioError>(prepared)
            })
            .transpose()?;
        Ok(VoiceStart {
            spatializer: self
                .spatializer
                .map(|spatializers| spatializers.prepare(memory))
                .transpose()?,
            effects: self.effects.prepare(memory)?,
            ambisonic,
            resample_history: crate::PreparedResampleHistory::new(channels, memory)?,
            mix_matrix: self
                .mix_matrix
                .map(|matrix| crate::PreparedMixMatrix::new(matrix, memory))
                .transpose()?,
            default_mix_matrix: self
                .default_mix_matrix
                .map(|matrix| crate::PreparedMixMatrix::new(matrix, memory))
                .transpose()?,
            time_stretch: self
                .time_stretch
                .map(|prepared| prepared.prepare(memory))
                .transpose()?,
            ducking: self.ducking,
            key_off: self.key_off,
            preset_pending: self.preset_pending,
            modulators: self.modulators,
            sends: self.sends,
            listeners: self.listeners,
            bus: self.bus,
            priority: self.priority,
            protected: self.protected,
            virtualization: self.virtualization,
            evicted_voice: self.evicted_voice,
            start_at: self.start_at.map(|time| schedule.time(time)).transpose()?,
            start_frame: self.start_frame,
            looping: self.looping,
            loop_region: self.loop_region,
            fade_in: self.fade_in,
            volume: self.volume,
            playback_rate: self.playback_rate,
            pan: self.pan,
            spatial: self
                .spatial
                .map(|spatial| spatial.prepare(memory))
                .transpose()?,
            ..Default::default()
        })
    }
}

impl<'a> BorrowedTimeStretch<'a> {
    pub(super) fn capture(
        prepared: &'a crate::voice::time_stretch::PreparedTimeStretch,
    ) -> Result<Self, crate::DspSnapshotError> {
        Ok(Self {
            options: prepared.options,
            channels: prepared.channels as u16,
            sample_rate: prepared.sample_rate,
            snapshot: prepared
                .needs_snapshot()
                .then(|| super::processor_snapshot::BorrowedSnapshot::time_stretch(prepared))
                .transpose()?,
        })
    }
}

impl RecordedTimeStretch {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        self.options.validate()?;
        if self.channels == 0
            || usize::from(self.channels) > crate::MAX_AUDIO_CHANNELS
            || self.sample_rate == 0
        {
            return Err(super::replay::invalid("invalid time-stretch format"));
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        memory: &crate::AudioMemory,
    ) -> Result<Box<crate::voice::time_stretch::PreparedTimeStretch>, AudioError> {
        self.validate()?;
        let mut prepared = crate::voice::time_stretch::PreparedTimeStretch::new(
            self.options,
            usize::from(self.channels),
            self.sample_rate,
            memory,
        )?;
        if let Some(snapshot) = self.snapshot {
            prepared
                .restore_snapshot(&snapshot)
                .map_err(|_| super::replay::invalid("invalid time-stretch processor state"))?;
            if prepared.options != self.options {
                return Err(super::replay::invalid(
                    "time-stretch snapshot options disagree",
                ));
            }
        }
        Ok(prepared)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedPlayback {
    pub voice_id: crate::VoiceId,
    pub source: RecordedSource,
    pub start: RecordedVoiceStart,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedSource {
    Midi {
        sampler: Box<super::RecordedMidiSampler>,
    },
    Stream {
        stream: super::RecordedStream,
        release: Option<super::RecordedStream>,
    },
    Graph {
        graph: Box<super::RecordedGraph>,
        replacement: Option<super::RecordedGraphReplacementState>,
    },
    Buffer {
        source: crate::voice::source::VoiceSource,
        samples: Vec<f32>,
        sample_rate: u32,
        channels: u16,
    },
    Oscillator {
        options: crate::OscillatorOptions,
    },
    Granular {
        samples: Vec<f32>,
        sample_rate: u32,
        channels: u16,
        options: crate::GranularOptions,
    },
}

#[derive(Serialize)]
pub(crate) struct BorrowedPlayback<'a> {
    pub(super) voice_id: crate::VoiceId,
    pub(super) source: BorrowedSource<'a>,
    pub(super) start: RecordedVoiceStart<
        super::effects::BorrowedEffectChain<'a>,
        BorrowedTimeStretch<'a>,
        super::spatializers::BorrowedSpatializers<'a>,
        &'a crate::ChannelMixMatrix,
        &'a crate::PreparedSpatialParams,
    >,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(
    clippy::large_enum_variant,
    reason = "inline borrowed recipes keep checkpoint serialization allocation-free"
)]
pub(super) enum BorrowedSource<'a> {
    Midi {
        sampler: crate::midi::sampler::recording::BorrowedMidiSampler<'a>,
    },
    Stream {
        stream: super::RecordedStream,
        release: Option<super::RecordedStream>,
    },
    Graph {
        graph: super::graph::BorrowedGraph<'a>,
        replacement: Option<super::graph_replacement::BorrowedReplacementState<'a>>,
    },
    Buffer {
        source: crate::voice::source::VoiceSource,
        samples: &'a [f32],
        sample_rate: u32,
        channels: u16,
    },
    Oscillator {
        options: crate::OscillatorOptions,
    },
    Granular {
        samples: &'a [f32],
        sample_rate: u32,
        channels: u16,
        options: crate::GranularOptions,
    },
}

impl<'a> BorrowedPlayback<'a> {
    pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
        let (voice_id, start, source) = match command {
            AudioCommand::PlayMidi {
                voice_id,
                sampler,
                start,
            } => (
                *voice_id,
                start,
                BorrowedSource::Midi {
                    sampler: crate::midi::sampler::recording::BorrowedMidiSampler::capture(sampler),
                },
            ),
            AudioCommand::PlayStream {
                voice_id,
                stream,
                release,
                start,
            } => (
                *voice_id,
                start,
                BorrowedSource::Stream {
                    stream: super::RecordedStream::capture(stream)?,
                    release: match release {
                        Some(release) => Some(super::RecordedStream::capture(release)?),
                        None => None,
                    },
                },
            ),
            AudioCommand::PlaySourceGraph {
                voice_id,
                graph,
                start,
            } => (
                *voice_id,
                start,
                BorrowedSource::Graph {
                    graph: super::graph::BorrowedGraph::capture(graph.recording_renderer())?,
                    replacement: super::graph_replacement::capture(graph)?,
                },
            ),
            AudioCommand::PlayVoice {
                voice_id,
                source,
                clip_data,
                clip_sample_rate,
                clip_channels,
                start,
            } => (
                *voice_id,
                start,
                BorrowedSource::Buffer {
                    source: *source,
                    samples: clip_data,
                    sample_rate: *clip_sample_rate,
                    channels: *clip_channels,
                },
            ),
            AudioCommand::PlayOscillator {
                voice_id,
                oscillator,
                start,
            } => (
                *voice_id,
                start,
                BorrowedSource::Oscillator {
                    options: *oscillator,
                },
            ),
            AudioCommand::PlayGranular {
                voice_id,
                granular,
                start,
            } => {
                let (samples, sample_rate, channels) = granular.capture_samples();
                (
                    *voice_id,
                    start,
                    BorrowedSource::Granular {
                        samples,
                        sample_rate,
                        channels,
                        options: granular.options(),
                    },
                )
            }
            _ => return None,
        };
        Some(Self {
            voice_id,
            source,
            start: RecordedVoiceStart::capture(start)?,
        })
    }
}

impl RecordedPlayback {
    pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
        if self
            .start
            .virtualization
            .volume_threshold_db
            .is_some_and(|db| !db.is_finite())
        {
            return Err(super::replay::invalid("non-finite virtual threshold"));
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
                    return Err(super::replay::invalid(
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
            crate::channels::ambisonics::normalize_rotation(rotation)?;
        }
        if !self.start.volume.is_finite()
            || !self.start.pan.is_finite()
            || !self.start.playback_rate.is_finite()
            || !self.start.fade_in.seconds.is_finite()
            || self.start.fade_in.seconds < 0.0
        {
            return Err(super::replay::invalid("invalid recorded voice start"));
        }
        for modulator in self.start.modulators.iter().flatten() {
            modulator.validate()?;
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        layout: &crate::SpeakerLayout,
        output_rate: u32,
        context: &mut super::graph_replay::ReplayContext,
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
                    crate::source_graph::runtime::replacement::GraphVoice::new(renderer)?;
                if let Some(replacement) = replacement {
                    let replacement = replacement.prepare(
                        output_rate,
                        &mut context.graphs,
                        &mut context.streams,
                    )?;
                    graph.replace(replacement).map_err(|_| {
                        super::replay::invalid("invalid recorded graph replacement")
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
                let crate::AudioClipData::Buffer(samples) = clip.data else {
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
                let granular = crate::voice::granular::Granulator::new(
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

pub(super) fn validate_samples(
    samples: &[f32],
    rate: u32,
    channels: u16,
) -> Result<(), AudioError> {
    if samples.is_empty() {
        return Err(super::replay::invalid("invalid recorded sample data"));
    }
    validate_pcm(samples, rate, channels)
}

pub(super) fn validate_pcm(samples: &[f32], rate: u32, channels: u16) -> Result<(), AudioError> {
    if rate == 0
        || channels == 0
        || usize::from(channels) > crate::MAX_AUDIO_CHANNELS
        || !samples.len().is_multiple_of(usize::from(channels))
        || samples.iter().any(|sample| !sample.is_finite())
    {
        return Err(super::replay::invalid("invalid recorded sample data"));
    }
    Ok(())
}
