use crate::voice::monitor::VoiceMonitorInternal;
use acacia_audio_spatial::PreparedReverbZonesInternal;
use std::sync::Arc;

use acacia_audio_clock::DspClock;
use acacia_audio_spatial::ListenerSet;
use acacia_audio_spatial::PreparedSpatialParams;

use crate::config::AudioConfig;

use crate::mixer::bus::Bus;

use crate::stream::diagnostics::AudioDiagnostics;

use crate::mixer::graph::BusGraph;

use acacia_audio_core::RenderLimits;

use crate::mixer::reclaim::{
    Reclaim, ReclaimReceiver, ReclaimSender, Reclaimer, drain_reclaims, reclaim_channel,
};

use crate::mixer::voice_table::{ScheduledTable, VoiceTable};

use acacia_audio_capture_api::FadeState;

use crate::voice::source::VoiceState;
use crate::voice::stream::StreamingVoiceSource;
use acacia_audio_core::{BusId, VoiceId};
#[cfg(feature = "test-support")]
pub mod checkpoint;
#[cfg(not(feature = "test-support"))]
pub(crate) mod checkpoint;
pub mod delivery;
#[cfg(feature = "test-support")]
pub mod groups;
#[cfg(not(feature = "test-support"))]
mod groups;
#[cfg(feature = "test-support")]
pub mod transitions;
#[cfg(not(feature = "test-support"))]
mod transitions;
#[cfg(feature = "test-support")]
pub mod virtualization;
#[cfg(not(feature = "test-support"))]
mod virtualization;

pub(crate) use render::graph_clip::MixerGraphClip;

pub use render::reflections::{ReflectionLimits, ReflectionStorage};

pub use render::reflections::RecordedReflections;

/// Per-voice render state held by the mixer on the audio thread.
#[derive(Debug)]
pub struct ActiveVoice {
    #[cfg(feature = "test-support")]
    pub reverb: reverb_zones::ReverbSends,
    #[cfg(not(feature = "test-support"))]
    pub(crate) reverb: reverb_zones::ReverbSends,
    #[cfg(feature = "test-support")]
    pub listener_occlusion:
        [Option<acacia_audio_spatial::OcclusionParams>; acacia_audio_spatial::MAX_LISTENERS],
    #[cfg(not(feature = "test-support"))]
    pub(crate) listener_occlusion:
        [Option<acacia_audio_spatial::OcclusionParams>; acacia_audio_spatial::MAX_LISTENERS],
    pub(crate) paths: acacia_audio_spatial::spatial::paths::VoicePaths,
    pub ambisonic: Option<Box<crate::PreparedAmbisonic>>,
    pub mix_matrix: Option<acacia_audio_core::PreparedMixMatrix>,
    pub default_mix_matrix: Option<acacia_audio_core::PreparedMixMatrix>,
    #[cfg(feature = "test-support")]
    pub physical_slot: Option<usize>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) physical_slot: Option<usize>,
    #[cfg(feature = "test-support")]
    pub time_stretch: Option<Box<crate::voice::time_stretch::PreparedTimeStretch>>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) time_stretch: Option<Box<crate::voice::time_stretch::PreparedTimeStretch>>,
    pub(crate) time_stretch_routes: [Option<crate::voice::stream::StreamPlaybackRoute>; 2],
    pub(crate) preset_pending: bool,
    pub(crate) group_start: Option<Arc<crate::voice::group::GroupStart>>,
    pub(crate) effect_tail: usize,
    pub(crate) key_off: bool,
    pub(crate) modulators:
        [Option<crate::voice::modulation::ModulatorState>; crate::MAX_MODULATORS],
    #[cfg(feature = "test-support")]
    pub pcm: [Option<Box<dyn acacia_audio_analysis::AudioAnalyzer>>;
        acacia_audio_pcm::MAX_SUBSCRIPTIONS],
    #[cfg(not(feature = "test-support"))]
    pub(crate) pcm: [Option<Box<dyn acacia_audio_analysis::AudioAnalyzer>>;
        acacia_audio_pcm::MAX_SUBSCRIPTIONS],
    #[cfg(feature = "test-support")]
    pub send_automation:
        [acacia_audio_clock::AutomationCurve; crate::voice::routing::MAX_VOICE_SENDS],
    #[cfg(not(feature = "test-support"))]
    pub(crate) send_automation:
        [acacia_audio_clock::AutomationCurve; crate::voice::routing::MAX_VOICE_SENDS],
    #[cfg(feature = "test-support")]
    pub sends: [Option<crate::VoiceSend>; crate::voice::routing::MAX_VOICE_SENDS],
    #[cfg(not(feature = "test-support"))]
    pub(crate) sends: [Option<crate::VoiceSend>; crate::voice::routing::MAX_VOICE_SENDS],
    #[cfg(feature = "test-support")]
    pub effects: crate::dsp::chain::EffectChain,
    #[cfg(not(feature = "test-support"))]
    pub(crate) effects: crate::dsp::chain::EffectChain,
    #[cfg(feature = "test-support")]
    pub tail_remaining: Option<usize>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) tail_remaining: Option<usize>,
    pub(crate) routing_epoch: u64,
    pub(crate) compensation_tail: usize,
    pub spatializer: Option<Box<acacia_audio_spatial::PreparedSpatializers>>,
    pub listeners: acacia_audio_spatial::ListenerSelection,
    pub monitor: Option<crate::VoiceMonitor>,
    pub(crate) marker_writer: Option<crate::voice::monitor::MarkerWriter>,
    pub id: VoiceId,
    pub sample_source: VoiceSampleSource,
    pub release_source: Option<StreamingVoiceSource>,
    pub clip_sample_rate: u32,
    pub clip_channels: u16,
    /// Interleaved sample position in the clip: the source frame times
    /// `clip_channels`. It is u64 on every target, like the loop region, so a
    /// long stream or a loop region past 2^32 frames keeps its place on a
    /// 32-bit `usize`.
    pub playback_position: u64,
    pub resample_phase: f64,
    pub(crate) resample_history: acacia_audio_core::resample::ResampleHistory,
    pub bus: BusId,
    pub priority: u8,
    pub protected: bool,
    #[cfg(feature = "test-support")]
    pub virtualization: crate::event::VirtualSettings,
    #[cfg(not(feature = "test-support"))]
    pub(crate) virtualization: crate::event::VirtualSettings,
    #[cfg(feature = "test-support")]
    /// Lost its physical slot under a behaviour that resumes on return.
    pub virtual_away: bool,
    #[cfg(not(feature = "test-support"))]
    /// Lost its physical slot under a behaviour that resumes on return.
    pub(crate) virtual_away: bool,
    pub(crate) evicted_voice: Option<VoiceId>,
    pub volume: f32,
    pub volume_fade: FadeState,
    pub ducking_fade: FadeState,
    pub ducking_sample: u64,
    #[cfg(feature = "test-support")]
    pub gain_automation: acacia_audio_clock::AutomationCurve,
    #[cfg(not(feature = "test-support"))]
    pub(crate) gain_automation: acacia_audio_clock::AutomationCurve,
    #[cfg(feature = "test-support")]
    pub pan_automation: acacia_audio_clock::AutomationCurve,
    #[cfg(not(feature = "test-support"))]
    pub(crate) pan_automation: acacia_audio_clock::AutomationCurve,
    #[cfg(feature = "test-support")]
    pub transpose_automation: acacia_audio_clock::AutomationCurve,
    #[cfg(not(feature = "test-support"))]
    pub(crate) transpose_automation: acacia_audio_clock::AutomationCurve,
    pub playback_rate: f32,
    #[cfg(feature = "test-support")]
    pub tape: FadeState,
    #[cfg(not(feature = "test-support"))]
    pub(crate) tape: FadeState,
    pub pan: f32,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub state: VoiceState,
    pub fade: FadeState,
    #[cfg(feature = "test-support")]
    pub seek_ramp: FadeState,
    #[cfg(not(feature = "test-support"))]
    pub(crate) seek_ramp: FadeState,
    pub(crate) transition_out: bool,
    #[cfg(feature = "test-support")]
    pub pending_seek: Option<playhead::PendingSeek>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) pending_seek: Option<playhead::PendingSeek>,
    #[cfg(feature = "test-support")]
    pub start_at: Option<acacia_audio_clock::ScheduledTime>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) start_at: Option<acacia_audio_clock::ScheduledTime>,
    #[cfg(feature = "test-support")]
    pub pending_stop: Option<stop::PendingStop>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) pending_stop: Option<stop::PendingStop>,
    pub spatial: Option<PreparedSpatialParams>,
}

impl ActiveVoice {
    pub(crate) fn mix_input_channels(&self) -> usize {
        if matches!(
            self.sample_source,
            VoiceSampleSource::Granular(_) | VoiceSampleSource::Midi(_)
        ) {
            2
        } else {
            usize::from(self.clip_channels)
        }
    }
    pub(crate) fn report(&self, state: crate::PlaybackState, sample: u64) {
        if state.is_terminal() {
            if let Some(group) = &self.group_start {
                if state == crate::PlaybackState::Rejected {
                    group.reject();
                } else {
                    group.cancel();
                }
            }
            for tap in self.pcm.iter().flatten() {
                tap.finish();
            }
        }
        if let Some(monitor) = &self.monitor {
            monitor.update(state, sample);
        }
    }
}

#[derive(Debug)]
pub enum VoiceSampleSource {
    Midi(Box<acacia_audio_midi::sampler::Sampler>),
    Oscillator(crate::voice::oscillator::Oscillator),
    Graph(Box<crate::source_graph::runtime::replacement::GraphVoice>),
    Granular(Box<crate::voice::granular::Granulator>),
    Buffer(Arc<[f32]>),
    Stream(StreamingVoiceSource),
}

#[derive(Debug)]
pub struct MixerEngine {
    command_position: crate::command_capture::receipt::RenderPosition,
    reverb_zones: Box<acacia_audio_spatial::PreparedReverbZones>,
    transitions: Box<[Option<Box<crate::command::VoiceTransition>>]>,
    pub graph: Box<BusGraph>,
    compensation: Option<Box<super::compensation::LatencyCompensation>>,
    pub master_id: BusId,
    pub listeners: ListenerSet,
    pub master_volume: f32,
    pub speed_of_sound: f32,
    pub clock: Arc<DspClock>,
    pub active_voices: VoiceTable,
    pub scheduled_voices: ScheduledTable,
    #[cfg(feature = "test-support")]
    pub render_limits: RenderLimits,
    #[cfg(not(feature = "test-support"))]
    render_limits: RenderLimits,
    #[cfg(feature = "test-support")]
    pub output_sample_rate: u32,
    #[cfg(not(feature = "test-support"))]
    output_sample_rate: u32,
    #[cfg(feature = "test-support")]
    pub mix_layout: Arc<crate::state::prepared_layout::PreparedLayout>,
    #[cfg(not(feature = "test-support"))]
    mix_layout: Arc<crate::state::prepared_layout::PreparedLayout>,
    #[cfg(feature = "test-support")]
    pub render_scratch: RenderScratch,
    #[cfg(not(feature = "test-support"))]
    render_scratch: RenderScratch,
    #[cfg(feature = "test-support")]
    pub spatial_voices:
        acacia_audio_core::memory::buffer::DspBuffer<crate::spatial::voice::SpatialVoiceState>,
    #[cfg(not(feature = "test-support"))]
    spatial_voices:
        acacia_audio_core::memory::buffer::DspBuffer<crate::spatial::voice::SpatialVoiceState>,
    reflections: Option<Box<ReflectionStorage>>,
    voice_ranking: Vec<(usize, f32)>,
    spatializer: acacia_audio_spatial::spatial::hrtf::Spatializer,
    diagnostics: AudioDiagnostics,
    reclaimer: Reclaimer,
    local_reclaim_rx: Option<ReclaimReceiver>,
    default_speed_of_sound: f32,
    delivery: Option<crate::voice::monitor::delivery::DeliveryQueue>,
}

#[cfg(feature = "test-support")]
pub mod scratch;
#[cfg(not(feature = "test-support"))]
mod scratch;

use scratch::RenderScratch;

impl MixerEngine {
    /// Build standalone mixer state. Reclaimed payloads remain queued until
    /// `drain_reclaims` is called or the mixer is dropped off the audio thread.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_from_config(config: &AudioConfig) -> Self {
        let diagnostics = AudioDiagnostics::default();
        Self::new_with_diagnostics(
            config,
            diagnostics,
            &acacia_audio_core::AudioMemory::default(),
        )
        .expect("standalone mixer storage")
    }
    test_access! {

        pub(crate) fn new_with_diagnostics(
            config: &AudioConfig,
            diagnostics: AudioDiagnostics,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            let (reclaim_tx, reclaim_rx) = reclaim_channel(config.virtual_voices as usize, memory)?;
            Self::build(config, diagnostics, reclaim_tx, Some(reclaim_rx), memory)
        }
    }

    fn build(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: ReclaimSender,
        local_reclaim_rx: Option<ReclaimReceiver>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let mix_layout =
            crate::state::prepared_layout::PreparedLayout::from_config(config, memory)?;
        let limits = RenderLimits::new(config.buffer_size as usize, mix_layout.channels());
        let render_scratch = RenderScratch::new(limits, memory)?;
        let master_id = BusId(0);
        let graph = BusGraph::from_config(config, &limits, memory)?;
        let physical_voices = config.physical_voices as usize;
        let virtual_voices = (config.virtual_voices as usize)
            .max(physical_voices.clamp(1, crate::mixer::voice_table::MAX_PHYSICAL_VOICES))
            .clamp(1, crate::mixer::voice_table::MAX_VIRTUAL_VOICES);
        let mut state = Self {
            command_position: Default::default(),
            reverb_zones: Box::default(),
            transitions: std::iter::repeat_with(|| None)
                .take(virtual_voices)
                .collect(),
            graph,
            compensation: None,
            master_id,
            listeners: ListenerSet::default(),
            master_volume: 1.0,
            speed_of_sound: config.speed_of_sound,
            clock: Arc::new(DspClock::new(config.sample_rate)),
            active_voices: VoiceTable::new(virtual_voices, memory)?,
            scheduled_voices: ScheduledTable::new(virtual_voices, memory)?,
            voice_ranking: Vec::with_capacity(virtual_voices),
            render_limits: limits,
            output_sample_rate: config.sample_rate,
            mix_layout,
            render_scratch,
            reflections: None,
            spatial_voices: acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
                physical_voices.clamp(1, 256),
                memory,
                |_| {
                    crate::spatial::voice::SpatialVoiceState::new(
                        config.spatializer,
                        config.sample_rate,
                        memory,
                    )
                },
            )?,
            spatializer: config.spatializer,
            diagnostics: diagnostics.clone(),
            reclaimer: Reclaimer::new(reclaim_tx, virtual_voices, diagnostics, memory)?,
            local_reclaim_rx,
            default_speed_of_sound: config.speed_of_sound,
            delivery: None,
        };
        state.prepare_render(limits, config.sample_rate)?;
        Ok(state)
    }

    pub fn find_bus_mut(&mut self, id: BusId) -> Option<&mut Bus> {
        self.graph.find_bus_mut(id)
    }

    /// Allocate every callback buffer for the accepted source and output shape.
    /// Later renders split oversized frame counts into chunks of `max_frames`.
    pub fn prepare_render(
        &mut self,
        limits: RenderLimits,
        sample_rate: u32,
    ) -> Result<(), acacia_audio_core::AudioError> {
        let limits = limits.normalized();
        let change_layout = self.mix_layout.channels() != limits.out_channels;
        let mix_layout = if change_layout {
            crate::state::prepared_layout::PreparedLayout::for_channels(
                limits.out_channels as u16,
                self.render_scratch.memory(),
            )?
        } else {
            Arc::clone(&self.mix_layout)
        };
        let speaker_output = if change_layout || self.render_scratch.speaker_output.is_none() {
            Some(
                acacia_audio_spatial::spatial::speaker_output::SpeakerOutput::new(
                    &mix_layout,
                    self.render_scratch.memory(),
                )?,
            )
        } else {
            None
        };
        let spatial_voices = if sample_rate != self.output_sample_rate {
            Some(acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
                self.spatial_voices.len(),
                self.render_scratch.memory(),
                |_| {
                    crate::spatial::voice::SpatialVoiceState::new(
                        self.spatializer,
                        sample_rate,
                        self.render_scratch.memory(),
                    )
                },
            )?)
        } else {
            None
        };
        let graph = self.graph.prepare_buffers(limits, sample_rate)?;
        self.render_scratch.prepare(limits)?;
        crate::voice::oscillator::Oscillator::prepare();
        self.mix_layout = mix_layout;
        if let Some(spatial_voices) = spatial_voices {
            self.spatial_voices = spatial_voices;
        }
        self.graph.install_buffers(graph);
        if let Some(output) = speaker_output {
            self.render_scratch.speaker_output = output;
        }
        self.render_limits = limits;
        self.output_sample_rate = sample_rate.max(1);
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn diagnostics(&self) -> crate::AudioDiagnosticsSnapshot {
        self.diagnostics.snapshot()
    }

    pub fn drain_reclaims(&self) -> usize {
        self.local_reclaim_rx.as_ref().map_or(0, drain_reclaims)
    }

    pub fn clock_handle(&self) -> Arc<DspClock> {
        Arc::clone(&self.clock)
    }

    pub fn advance_clock(&self, frames: u64) {
        self.clock.advance(frames);
    }
}

#[cfg(feature = "test-support")]
pub mod commands;
#[cfg(not(feature = "test-support"))]
mod commands;
#[cfg(feature = "test-support")]
pub mod effects;
#[cfg(not(feature = "test-support"))]
mod effects;
#[cfg(feature = "test-support")]
pub mod playhead;
#[cfg(not(feature = "test-support"))]
pub(crate) mod playhead;
pub mod render;
#[cfg(feature = "test-support")]
pub mod reverb_zones;
#[cfg(not(feature = "test-support"))]
pub(crate) mod reverb_zones;
#[cfg(feature = "test-support")]
pub mod stop;
#[cfg(not(feature = "test-support"))]
pub(crate) mod stop;

#[cfg(test)]
#[path = "../tests/mixer/spatial_memory.rs"]
mod spatial_memory_tests;

pub trait MixerEngineInternal: Sized {
    fn apply_runtime_update(
        &mut self,
        receiver: &mut acacia_audio_clock::transport::RuntimeReceiver<
            crate::state::RuntimeAudioCommand,
        >,
        update: Box<crate::mixer::runtime_update::RuntimeUpdate>,
        generation: u64,
    );

    fn can_accept_command(&mut self) -> bool;

    fn defer_publications(&mut self, queue: crate::voice::monitor::delivery::DeliveryQueue);

    fn new_realtime(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: ReclaimSender,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError>;

    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    fn reclaim_command(&mut self, command: crate::AudioCommand) -> Result<(), crate::AudioCommand>;

    fn render_resources(
        &self,
    ) -> Result<crate::mixer::control::RenderResources, acacia_audio_core::AudioError>;

    fn reset_runtime_generation(&mut self);
}

impl MixerEngineInternal for MixerEngine {
    fn apply_runtime_update(
        &mut self,
        receiver: &mut acacia_audio_clock::transport::RuntimeReceiver<
            crate::state::RuntimeAudioCommand,
        >,
        mut update: Box<crate::mixer::runtime_update::RuntimeUpdate>,
        generation: u64,
    ) {
        if update.generation == generation {
            let next = update
                .receiver
                .take()
                .expect("runtime update owns a receiver");
            update.receiver = Some(std::mem::replace(receiver, next));
            let graph = update.graph.take().expect("runtime update owns its graph");
            self.apply_command(crate::AudioCommand::SetBusGraph { graph })
                .expect("runtime update admission reserves two reclaims");
        }
        self.reclaimer.defer(Reclaim::RuntimeUpdate(update));
    }

    fn can_accept_command(&mut self) -> bool {
        self.reclaimer.prepare_command()
    }

    fn defer_publications(&mut self, queue: crate::voice::monitor::delivery::DeliveryQueue) {
        self.delivery = Some(queue);
    }

    fn new_realtime(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: ReclaimSender,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Self::build(config, diagnostics, reclaim_tx, None, memory)
    }

    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    fn reclaim_command(
        &mut self,
        mut command: crate::AudioCommand,
    ) -> Result<(), crate::AudioCommand> {
        if !self.can_accept_command() || self.prepare_delivery_command(&command).is_err() {
            return Err(command);
        }
        if let Some(queue) = &self.delivery {
            command.route_delivery(queue.clone());
        }
        command.report_retired(crate::PlaybackState::Stopped, self.clock.current_samples());
        self.reclaimer.defer(Reclaim::Command(command));
        Ok(())
    }

    fn render_resources(
        &self,
    ) -> Result<crate::mixer::control::RenderResources, acacia_audio_core::AudioError> {
        Ok(crate::mixer::control::RenderResources {
            physical_voices: self.spatial_voices.len(),
            meters: super::graph::prepared_meters::PreparedMeters::new(
                self.graph
                    .buses
                    .iter()
                    .map(|bus| Ok(Arc::clone(&bus.meter))),
                self.render_scratch.memory(),
            )?,
            limits: self.render_limits,
            mix_layout: Arc::clone(&self.mix_layout),
            sample_rate: self.output_sample_rate,
        })
    }

    fn reset_runtime_generation(&mut self) {
        self.reclaimer.retry_pending();
        let reclaimer = &mut self.reclaimer;
        let sample = self.clock.current_samples();
        self.active_voices.drain(|voice| {
            voice.report(crate::PlaybackState::Stopped, sample);
            reclaimer.defer(Reclaim::Voice(voice));
        });
        self.scheduled_voices.drain(|scheduled| {
            scheduled
                .voice
                .report(crate::PlaybackState::Stopped, sample);
            reclaimer.defer(Reclaim::Voice(scheduled.voice));
        });
        for slot in &mut self.transitions {
            if let Some(group) = slot.take() {
                group.report(crate::PlaybackState::Stopped, sample);
                reclaimer.defer(Reclaim::Command(crate::AudioCommand::TransitionGroup(
                    group,
                )));
            }
        }
        if let Some(delivery) = &self.delivery {
            delivery.retire(sample);
        }
        if let Some(storage) = self.reflections.take() {
            reclaimer.defer(Reclaim::Command(crate::AudioCommand::Reflect(
                crate::command::ReflectCommand::Prepare { storage },
            )));
        }
        self.master_volume = 1.0;
        self.speed_of_sound = self.default_speed_of_sound;
        self.listeners = ListenerSet::default();
        self.reverb_zones.clear();
        self.clock.set_paused(false);
        self.graph.reset();
        if let Some(compensation) = &mut self.compensation {
            compensation.disable();
        }
        for spatial in &mut self.spatial_voices {
            spatial.reset();
        }
    }
}
