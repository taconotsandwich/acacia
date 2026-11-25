use super::{
    RecordedPlayback, RecordedVoiceStart,
    effects::BorrowedEffectChain,
    source::{BorrowedPlayback, BorrowedSource},
};
use acacia_audio_mixer::command::transition::ActiveVoiceInternal;
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;

use acacia_audio_mixer::mixer::state::{ActiveVoice, VoiceSampleSource};
use acacia_audio_voice::voice::source::VoiceState;

use acacia_audio_capture_api::{BorrowedSampleBits, RecordedFade};
use acacia_audio_clock::clock::deadline::RecordedScheduledTime;
use acacia_audio_clock::{AutomationCurve, AutomationPoint, Fade};
use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedPreparedVoice<
    P = RecordedPlayback,
    A = Vec<AutomationPoint>,
    H = Vec<u32>,
    D = super::RecordedAnalyzer,
    S = Vec<u8>,
    M = Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
> {
    pub playback: P,
    pub source_snapshot: Option<S>,
    pub release_snapshot: Option<S>,
    pub stream_routes: [Option<RecordedStreamRoute>; 2],
    pub state: VoiceState,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub virtual_away: bool,
    pub transport: RecordedVoiceTransport<S, M>,
    pub reverb: RecordedReverbSends,
    pub listener_occlusion:
        [Option<acacia_audio_spatial::OcclusionParams>; acacia_audio_spatial::MAX_LISTENERS],
    pub paths: acacia_audio_spatial::spatial::paths::VoicePaths,
    pub fade: RecordedFade,
    pub ducking: RecordedFade,
    pub ducking_sample: u64,
    pub volume_fade: RecordedFade,
    pub tape: RecordedFade,
    pub seek_ramp: RecordedFade,
    pub gain_automation: A,
    pub pan_automation: A,
    pub transpose_automation: A,
    pub send_automation: [A; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub analyzers: [Option<D>; acacia_audio_pcm::MAX_SUBSCRIPTIONS],
    pub resample_phase_bits: u64,
    pub resample_history_bits: H,
    pub modulators: [Option<acacia_audio_voice::voice::modulation::RecordedModulator>;
        acacia_audio_voice::voice::modulation::MAX_MODULATORS],
}
test_access! {

pub(crate) type BorrowedPreparedVoice<'a> = RecordedPreparedVoice<
    BorrowedPlayback<'a>,
    &'a [AutomationPoint],
    BorrowedSampleBits<'a>,
    super::analyzers::BorrowedAnalyzer<'a>,
    acacia_audio_mixer::processor_snapshot::BorrowedSnapshot<'a>,
    acacia_audio_midi::sampler::recording::BorrowedMidiSampler<'a>,
>;
}

#[cfg(feature = "test-support")]
pub mod seek;
#[cfg(not(feature = "test-support"))]
mod seek;
#[cfg(feature = "test-support")]
pub mod streams;
#[cfg(not(feature = "test-support"))]
mod streams;
#[cfg(feature = "test-support")]
pub mod transport;
#[cfg(not(feature = "test-support"))]
mod transport;
pub use seek::RecordedPendingSeek;
pub use streams::RecordedStreamRoute;
pub use transport::{RecordedPendingStop, RecordedReverbSends, RecordedVoiceTransport};

impl<'a> BorrowedPreparedVoice<'a> {
    pub(crate) fn without_checkpoint_payloads(mut self) -> Self {
        for analyzer in self.analyzers.iter_mut().flatten() {
            analyzer.history =
                Some(acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::empty());
        }
        if let Some(RecordedPendingSeek::Midi { sampler, .. }) = &mut self.transport.seek {
            sampler.without_pcm();
        }
        match &mut self.playback.source {
            BorrowedSource::Midi { sampler } => sampler.without_pcm(),
            BorrowedSource::Buffer { samples, .. } | BorrowedSource::Granular { samples, .. } => {
                *samples = &[];
            }
            BorrowedSource::Graph { graph, replacement } => {
                graph.without_pcm();
                if let Some(replacement) = replacement {
                    replacement.graph.without_pcm();
                }
            }
            _ => {}
        }
        self
    }
    test_access! {

        pub(crate) fn capture(voice: &'a ActiveVoice) -> Option<Self> {
            let source = match &voice.sample_source {
                VoiceSampleSource::Midi(sampler) if voice.release_source.is_none() => {
                    BorrowedSource::Midi {
                        sampler: acacia_audio_midi::sampler::recording::BorrowedMidiSampler::capture(sampler),
                    }
                }
                VoiceSampleSource::Buffer(samples) if voice.release_source.is_none() => {
                    BorrowedSource::Buffer {
                        source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
                        samples,
                        sample_rate: voice.clip_sample_rate,
                        channels: voice.clip_channels,
                    }
                }
                VoiceSampleSource::Stream(stream) => BorrowedSource::Stream {
                    stream: stream.recorded_stream()?,
                    release: match &voice.release_source {
                        Some(release) => Some(release.recorded_stream()?),
                        None => None,
                    },
                },
                VoiceSampleSource::Oscillator(oscillator) if voice.release_source.is_none() => {
                    BorrowedSource::Oscillator {
                        options: oscillator.options(),
                    }
                }
                VoiceSampleSource::Granular(granular) if voice.release_source.is_none() => {
                    let (samples, sample_rate, channels) = granular.capture_samples();
                    BorrowedSource::Granular {
                        samples,
                        sample_rate,
                        channels,
                        options: granular.options(),
                    }
                }
                VoiceSampleSource::Graph(graph) if voice.release_source.is_none() => {
                    BorrowedSource::Graph {
                        graph: super::graph::BorrowedGraph::checkpoint(graph.recording_renderer())?,
                        replacement: super::graph_replacement::capture(graph)?,
                    }
                }
                _ => return None,
            };
            let source_snapshot = match &voice.sample_source {
                VoiceSampleSource::Oscillator(source) => {
                    Some(acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::oscillator(source).ok()?)
                }
                VoiceSampleSource::Granular(source) => {
                    Some(acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::granular(source).ok()?)
                }
                VoiceSampleSource::Stream(source) => {
                    Some(acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::stream(source).ok()?)
                }
                _ => None,
            };
            if voice.clip_channels == 0 || voice.state == VoiceState::Inactive {
                return None;
            }
            let modulators = voice
                .modulators
                .map(|state| state.map(|state| state.snapshot()));
            let start = RecordedVoiceStart {
                spatializer: match &voice.spatializer {
                    Some(prepared) => Some(super::spatializers::BorrowedSpatializers::capture(
                        prepared,
                    )?),
                    None => None,
                },
                effects: BorrowedEffectChain::capture(&voice.effects)?,
                ambisonic: voice
                    .ambisonic
                    .as_ref()
                    .map(|value| (value.options, value.source_rotation)),
                mix_matrix: voice.mix_matrix.as_deref(),
                default_mix_matrix: voice.default_mix_matrix.as_deref(),
                time_stretch: voice
                    .time_stretch
                    .as_ref()
                    .map(|value| super::source::BorrowedTimeStretch::capture(value))
                    .transpose()
                    .ok()?,
                ducking: Default::default(),
                key_off: voice.key_off,
                preset_pending: voice.preset_pending,
                modulators: modulators.map(|state| state.map(|state| state.definition)),
                sends: voice.sends,
                listeners: voice.listeners,
                bus: voice.bus,
                priority: voice.priority,
                protected: voice.protected,
                virtualization: voice.virtualization,
                evicted_voice: voice.evicted_voice,
                start_at: voice
                    .start_at
                    .as_ref()
                    .map(RecordedScheduledTime::from),
                start_frame: voice.playback_position / u64::from(voice.clip_channels),
                looping: voice.looping,
                loop_region: voice.loop_region.clone(),
                fade_in: Fade::NONE,
                volume: voice.volume,
                playback_rate: voice.playback_rate,
                pan: voice.pan,
                spatial: voice.spatial.as_ref(),
            };
            let mut analyzers = std::array::from_fn(|_| None);
            for (slot, analyzer) in analyzers.iter_mut().zip(&voice.pcm) {
                if let Some(analyzer) = analyzer {
                    *slot = Some(super::RecordedAnalyzer::borrowed(analyzer.as_ref())?);
                }
            }
            Some(Self {
                stream_routes: streams::capture(voice)?,
                source_snapshot,
                release_snapshot: voice
                    .release_source
                    .as_ref()
                    .map(acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::stream)
                    .transpose()
                    .ok()?,
                transport: RecordedVoiceTransport::capture(voice)?,
                reverb: RecordedReverbSends::capture(&voice.reverb)?,
                listener_occlusion: voice.listener_occlusion,
                paths: voice.paths,
                modulators,
                resample_phase_bits: voice.resample_phase.to_bits(),
                resample_history_bits: BorrowedSampleBits(voice.resample_history.samples()),
                playback: BorrowedPlayback {
                    voice_id: voice.id,
                    start,
                    source,
                },
                state: voice.state,
                virtual_away: voice.virtual_away,
                fade: RecordedFade::capture(&voice.fade)?,
                ducking: RecordedFade::capture(&voice.ducking_fade)?,
                ducking_sample: voice.ducking_sample,
                volume_fade: RecordedFade::capture(&voice.volume_fade)?,
                tape: RecordedFade::capture(&voice.tape)?,
                seek_ramp: RecordedFade::capture(&voice.seek_ramp)?,
                gain_automation: voice.gain_automation.points(),
                pan_automation: voice.pan_automation.points(),
                transpose_automation: voice.transpose_automation.points(),
                send_automation: std::array::from_fn(|slot| voice.send_automation[slot].points()),
                analyzers,
            })
        }
    }
}

impl RecordedPreparedVoice {
    test_access! {
        pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
            let prepared = match &self.playback.source {
                super::RecordedSource::Buffer { .. } | super::RecordedSource::Midi { .. } => {
                    self.source_snapshot.is_none() && self.release_snapshot.is_none()
                }
                super::RecordedSource::Stream { stream, release } => {
                    self.source_snapshot.is_some()
                        && self.release_snapshot.is_some() == release.is_some()
                        && stream.claimed_cursor.is_some()
                        && release
                            .as_ref()
                            .is_none_or(|release| release.claimed_cursor.is_some())
                }
                super::RecordedSource::Oscillator { .. } | super::RecordedSource::Granular { .. } => {
                    self.source_snapshot.is_some() && self.release_snapshot.is_none()
                }
                super::RecordedSource::Graph { graph, replacement } => {
                    graph.history.is_some()
                        && replacement
                            .as_ref()
                            .is_none_or(|replacement| replacement.graph.history.is_some())
                        && self.source_snapshot.is_none()
                        && self.release_snapshot.is_none()
                }
            };
            if !prepared {
                return Err(super::replay::invalid(
                    "recorded source does not contain the required playback state",
                ));
            }
            self.playback.validate(rate)?;
            if let Some(RecordedPendingSeek::Midi { sampler, .. }) = &self.transport.seek {
                if !matches!(self.playback.source, super::RecordedSource::Midi { .. }) {
                    return Err(super::replay::invalid(
                        "pending MIDI seek requires a MIDI source",
                    ));
                }
                sampler.validate(rate)?;
            }
            streams::validate(self.stream_routes, &self.playback.source)?;
            let channels = match &self.playback.source {
                super::RecordedSource::Buffer { channels, .. } => *channels,
                super::RecordedSource::Stream { stream, .. } => stream.channels,
                super::RecordedSource::Oscillator { .. }
                | super::RecordedSource::Granular { .. }
                | super::RecordedSource::Midi { .. } => 1,
                super::RecordedSource::Graph { graph, .. } => graph.channels()?,
            };
            if let Some(RecordedPendingSeek::Stream { stream, .. }) = &self.transport.seek
                && (stream.channels != channels
                    || self
                        .playback
                        .start
                        .time_stretch
                        .as_ref()
                        .is_some_and(|processor| {
                            processor.channels != stream.channels
                                || processor.sample_rate != stream.sample_rate
                        }))
            {
                return Err(super::replay::invalid(
                    "pending stream changes the prepared voice format",
                ));
            }
            acacia_audio_core::resample::ResampleHistory::validate_recorded(
                &self.resample_history_bits,
                channels,
            )?;
            if !matches!(self.playback.source, super::RecordedSource::Stream { .. })
                && self
                    .resample_history_bits
                    .iter()
                    .any(|bits| !f32::from_bits(*bits).is_finite())
            {
                return Err(super::replay::invalid(
                    "non-finite buffered resampling history",
                ));
            }
            let phase = f64::from_bits(self.resample_phase_bits);
            if !phase.is_finite()
                || phase < 0.0
                || self
                    .modulators
                    .map(|state| state.map(|state| state.definition))
                    != self.playback.start.modulators
            {
                return Err(super::replay::invalid(
                    "invalid recorded voice playback history",
                ));
            }
            for modulator in self.modulators.iter().flatten() {
                modulator.validate()?;
            }
            if self.state == VoiceState::Inactive {
                return Err(super::replay::invalid("inactive recorded voice"));
            }
            self.transport.validate()?;
            self.reverb.validate()?;
            for params in self.listener_occlusion.iter().flatten() {
                params.validate()?;
            }
            self.paths.validate()?;
            for analyzer in self.analyzers.iter().flatten() {
                analyzer.validate()?;
            }
            self.fade.validate()?;
            self.ducking.validate()?;
            self.volume_fade.validate()?;
            self.tape.validate()?;
            self.seek_ramp.validate()?;
            AutomationCurve::validate_points_range(&self.gain_automation, 0.0, f32::MAX)?;
            AutomationCurve::validate_points_range(&self.pan_automation, -1.0, 1.0)?;
            AutomationCurve::validate_points_range(&self.transpose_automation, -24.0, 24.0)?;
            for curve in &self.send_automation {
                AutomationCurve::validate_points_range(curve, 0.0, f32::MAX)?;
            }
            Ok(())
        }
    }

    test_access! {

        pub(crate) fn prepare(
            self,
            layout: &acacia_audio_core::SpeakerLayout,
            rate: u32,
            context: &mut super::graph_replay::ReplayContext,
        ) -> Result<ActiveVoice, AudioError> {
            self.validate(rate)?;
            let mut command = self.playback.prepare(layout, rate, context)?;
            let time_stretch = match &mut command {
                acacia_audio_mixer::AudioCommand::PlayVoice { start, .. }
                | acacia_audio_mixer::AudioCommand::PlayStream { start, .. }
                | acacia_audio_mixer::AudioCommand::PlayOscillator { start, .. }
                | acacia_audio_mixer::AudioCommand::PlayGranular { start, .. }
                | acacia_audio_mixer::AudioCommand::PlayMidi { start, .. }
                | acacia_audio_mixer::AudioCommand::PlaySourceGraph { start, .. } => start.time_stretch.take(),
                _ => unreachable!("validated source"),
            };
            let mut voice = ActiveVoice::from_prepared(command, rate)?;
            if let Some(snapshot) = self.source_snapshot {
                match &mut voice.sample_source {
                    VoiceSampleSource::Oscillator(source) => source.load_snapshot(&snapshot),
                    VoiceSampleSource::Granular(source) => source.load_snapshot(&snapshot),
                    VoiceSampleSource::Stream(source) => source.load_snapshot(&snapshot),
                    _ => unreachable!("validated source snapshot"),
                }
                .map_err(|_| super::replay::invalid("invalid source playback state"))?;
            }
            if let Some(snapshot) = self.release_snapshot {
                voice
                    .release_source
                    .as_mut()
                    .expect("validated release source")
                    .load_snapshot(&snapshot)
                    .map_err(|_| super::replay::invalid("invalid release playback state"))?;
            }
            streams::restore(self.stream_routes, &mut voice);
            voice.time_stretch = time_stretch;
            voice.resample_phase = f64::from_bits(self.resample_phase_bits);
            voice
                .resample_history
                .restore_recorded(&self.resample_history_bits, voice.clip_channels)?;
            for (slot, recorded) in voice.modulators.iter_mut().zip(self.modulators) {
                *slot = recorded
                    .map(acacia_audio_voice::voice::modulation::RecordedModulator::prepare)
                    .transpose()?;
            }
            for (slot, analyzer) in voice.pcm.iter_mut().zip(self.analyzers) {
                *slot = analyzer
                    .map(|analyzer| context.analyzers.prepare(analyzer))
                    .transpose()?;
            }
            voice.state = self.state;
            voice.virtual_away = self.virtual_away;
            self.transport.restore(&mut voice, context)?;
            voice.reverb = self.reverb.prepare();
            voice.listener_occlusion = self.listener_occlusion;
            voice.paths = self.paths;
            voice.fade = self.fade.prepare();
            voice.ducking_fade = self.ducking.prepare();
            voice.ducking_sample = self.ducking_sample;
            voice.volume_fade = self.volume_fade.prepare();
            voice.tape = self.tape.prepare();
            voice.seek_ramp = self.seek_ramp.prepare();
            voice.gain_automation =
                AutomationCurve::new(&self.gain_automation, &context.graphs.memory)?;
            voice.pan_automation = AutomationCurve::new(&self.pan_automation, &context.graphs.memory)?;
            voice.transpose_automation =
                AutomationCurve::new(&self.transpose_automation, &context.graphs.memory)?;
            for (curve, points) in voice.send_automation.iter_mut().zip(self.send_automation) {
                *curve = AutomationCurve::new(&points, &context.graphs.memory)?;
            }
            Ok(voice)
        }
    }
}
