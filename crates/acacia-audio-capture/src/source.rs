use crate::RecordedGraph;
use acacia_audio_source_graph::runtime::replacement::GraphVoiceInternal;
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;
use acacia_audio_voice::voice::time_stretch::processor::PreparedTimeStretchInternal;
use serde::{Deserialize, Serialize};

use acacia_audio_clock::clock::deadline::RecordedScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::{AudioCommand, VoiceStart};

#[cfg(feature = "test-support")]
pub mod pcm;
#[cfg(not(feature = "test-support"))]
mod pcm;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedTimeStretch<S = Vec<u8>> {
    pub options: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
    pub channels: u16,
    pub sample_rate: u32,
    pub snapshot: Option<S>,
}

pub(super) type BorrowedTimeStretch<'a> =
    RecordedTimeStretch<acacia_audio_mixer::processor_snapshot::BorrowedSnapshot<'a>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVoiceStart<
    E = super::RecordedEffectChain,
    T = RecordedTimeStretch,
    S = super::RecordedSpatializers,
    M = acacia_audio_core::ChannelMixMatrix,
    P = acacia_audio_spatial::SpatialParams,
> {
    pub effects: E,
    pub ambisonic: Option<(acacia_audio_spatial::AmbisonicOptions, glam::Quat)>,
    pub mix_matrix: Option<M>,
    pub default_mix_matrix: Option<M>,
    pub time_stretch: Option<T>,
    pub ducking: acacia_audio_mixer::command::DuckingRamp,
    pub key_off: bool,
    pub preset_pending: bool,
    pub modulators: [Option<acacia_audio_voice::voice::modulation::Modulator>;
        acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    pub sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
        acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub listeners: acacia_audio_spatial::ListenerSelection,
    pub bus: acacia_audio_core::BusId,
    pub priority: u8,
    pub protected: bool,
    #[serde(
        default,
        skip_serializing_if = "acacia_audio_mixer::event::VirtualSettings::is_default"
    )]
    pub virtualization: acacia_audio_mixer::event::VirtualSettings,
    pub evicted_voice: Option<acacia_audio_core::VoiceId>,
    pub start_at: Option<RecordedScheduledTime>,
    pub start_frame: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub fade_in: acacia_audio_clock::Fade,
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
        &'a acacia_audio_core::ChannelMixMatrix,
        &'a acacia_audio_spatial::PreparedSpatialParams,
    >
{
    test_access! {
        fn capture(start: &'a VoiceStart) -> Option<Self> {
            let start_at = start
                .start_at
                .as_ref()
                .map(RecordedScheduledTime::from);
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
}

impl RecordedVoiceStart {
    fn prepare(
        self,
        channels: u16,
        layout: &acacia_audio_core::SpeakerLayout,
        schedule: &mut acacia_audio_clock::clock::deadline::ReplaySchedule,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<VoiceStart, AudioError> {
        let ambisonic = self
            .ambisonic
            .map(|(options, rotation)| {
                let mut prepared =
                    acacia_audio_mixer::PreparedAmbisonic::new(options, layout, memory)?;
                acacia_audio_core::channels::ambisonics::normalize_rotation(rotation)?;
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
            resample_history: acacia_audio_core::PreparedResampleHistory::new(channels, memory)?,
            mix_matrix: self
                .mix_matrix
                .map(|matrix| acacia_audio_core::PreparedMixMatrix::new(matrix, memory))
                .transpose()?,
            default_mix_matrix: self
                .default_mix_matrix
                .map(|matrix| acacia_audio_core::PreparedMixMatrix::new(matrix, memory))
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
    test_access! {
        pub(super) fn capture(
            prepared: &'a acacia_audio_voice::voice::time_stretch::PreparedTimeStretch,
        ) -> Result<Self, acacia_audio_effects::DspSnapshotError> {
            Ok(Self {
                options: prepared.options,
                channels: prepared.channels as u16,
                sample_rate: prepared.sample_rate,
                snapshot: prepared
                    .needs_snapshot()
                    .then(|| acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::time_stretch(prepared))
                    .transpose()?,
            })
        }
    }
}

impl RecordedTimeStretch {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            self.options.validate()?;
            if self.channels == 0
                || usize::from(self.channels) > acacia_audio_core::MAX_AUDIO_CHANNELS
                || self.sample_rate == 0
            {
                return Err(super::replay::invalid("invalid time-stretch format"));
            }
            Ok(())
        }
    }

    pub(super) fn prepare(
        self,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>, AudioError> {
        self.validate()?;
        let mut prepared = acacia_audio_voice::voice::time_stretch::PreparedTimeStretch::new(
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
pub struct RecordedPlayback<
    GraphDefinition = acacia_audio_source_graph::definition::SourceGraphDefinition<
        acacia_audio_source_graph::MixerHost,
    >,
> {
    pub voice_id: acacia_audio_core::VoiceId,
    pub source: RecordedSource<GraphDefinition>,
    pub start: RecordedVoiceStart,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedSource<
    GraphDefinition = acacia_audio_source_graph::definition::SourceGraphDefinition<
        acacia_audio_source_graph::MixerHost,
    >,
> {
    Midi {
        sampler: Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
    },
    Stream {
        stream: super::RecordedStream,
        release: Option<super::RecordedStream>,
    },
    Graph {
        graph: Box<super::RecordedGraph<GraphDefinition>>,
        replacement:
            Option<super::RecordedGraphReplacementState<Box<RecordedGraph<GraphDefinition>>>>,
    },
    Buffer {
        source: acacia_audio_voice::voice::source::VoiceSource,
        samples: Vec<f32>,
        sample_rate: u32,
        channels: u16,
    },
    Oscillator {
        options: acacia_audio_voice::voice::oscillator::OscillatorOptions,
    },
    Granular {
        samples: Vec<f32>,
        sample_rate: u32,
        channels: u16,
        options: acacia_audio_voice::voice::granular::GranularOptions,
    },
}
test_access! {

#[derive(Serialize)]
pub(crate) struct BorrowedPlayback<'a> {
    pub(super) voice_id: acacia_audio_core::VoiceId,
    pub(super) source: BorrowedSource<'a>,
    pub(super) start: RecordedVoiceStart<
        super::effects::BorrowedEffectChain<'a>,
        BorrowedTimeStretch<'a>,
        super::spatializers::BorrowedSpatializers<'a>,
        &'a acacia_audio_core::ChannelMixMatrix,
        &'a acacia_audio_spatial::PreparedSpatialParams,
    >,
}
}

test_access! {

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(
    clippy::large_enum_variant,
    reason = "inline borrowed recipes keep checkpoint serialization allocation-free"
)]
pub(super) enum BorrowedSource<'a> {
    Midi {
        sampler: acacia_audio_midi::sampler::recording::BorrowedMidiSampler<'a>,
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
        source: acacia_audio_voice::voice::source::VoiceSource,
        samples: &'a [f32],
        sample_rate: u32,
        channels: u16,
    },
    Oscillator {
        options: acacia_audio_voice::voice::oscillator::OscillatorOptions,
    },
    Granular {
        samples: &'a [f32],
        sample_rate: u32,
        channels: u16,
        options: acacia_audio_voice::voice::granular::GranularOptions,
    },
}
}

impl<'a> BorrowedPlayback<'a> {
    test_access! {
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
                        sampler: acacia_audio_midi::sampler::recording::BorrowedMidiSampler::capture(sampler),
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
                        stream: super::stream::capture_stream(stream)?,
                        release: match release {
                            Some(release) => Some(super::stream::capture_stream(release)?),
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
        || usize::from(channels) > acacia_audio_core::MAX_AUDIO_CHANNELS
        || !samples.len().is_multiple_of(usize::from(channels))
        || samples.iter().any(|sample| !sample.is_finite())
    {
        return Err(super::replay::invalid("invalid recorded sample data"));
    }
    Ok(())
}

mod playback;
