use std::sync::Arc;

use crate::ListenerSet;
use crate::clock::DspClock;
use crate::command::SpatialParams;
use crate::config::AudioConfig;
use crate::mixer::bus::Bus;
use crate::mixer::diagnostics::AudioDiagnostics;
use crate::mixer::graph::BusGraph;
use crate::mixer::limits::RenderLimits;
use crate::mixer::reclaim::{
    Reclaim, ReclaimReceiver, ReclaimSender, Reclaimer, drain_reclaims, reclaim_channel,
};
use crate::mixer::voice_table::{ScheduledTable, VoiceTable};
use crate::voice::fade::FadeState;
use crate::voice::source::VoiceState;
use crate::voice::stream::StreamingVoiceSource;
use crate::{BusId, VoiceId};
pub(crate) mod checkpoint;
mod groups;
mod transitions;
mod virtualization;
pub(crate) use render::graph_clip::GraphClip;

/// Per-voice render state held by the mixer on the audio thread.
#[derive(Debug)]
pub struct ActiveVoice {
    pub(crate) reverb: reverb_zones::ReverbSends,
    pub(crate) listener_occlusion: [Option<crate::OcclusionParams>; crate::MAX_LISTENERS],
    pub ambisonic: Option<Box<crate::PreparedAmbisonic>>,
    pub mix_matrix: Option<crate::ChannelMixMatrix>,
    pub default_mix_matrix: Option<crate::ChannelMixMatrix>,
    pub(crate) physical_slot: Option<usize>,
    pub(crate) time_stretch: Option<Box<crate::voice::time_stretch::PreparedTimeStretch>>,
    pub(crate) time_stretch_routes: [Option<crate::voice::stream::StreamPlaybackRoute>; 2],
    pub(crate) group_start: Option<Arc<crate::voice::group::GroupStart>>,
    pub(crate) effect_tail: usize,
    pub(crate) key_off: bool,
    pub(crate) modulators:
        [Option<crate::voice::modulation::ModulatorState>; crate::MAX_MODULATORS],
    pub(crate) pcm:
        [Option<Box<dyn crate::mixer::analysis::AudioAnalyzer>>; crate::pcm::MAX_SUBSCRIPTIONS],
    pub(crate) send_automation: [crate::AutomationCurve; crate::voice::routing::MAX_VOICE_SENDS],
    pub(crate) sends: [Option<crate::VoiceSend>; crate::voice::routing::MAX_VOICE_SENDS],
    pub(crate) effects: crate::dsp::chain::EffectChain,
    pub(crate) tail_remaining: Option<usize>,
    pub(crate) routing_epoch: u64,
    pub(crate) compensation_tail: usize,
    pub spatializer: Option<Box<crate::PreparedSpatializers>>,
    pub listeners: crate::ListenerSelection,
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
    pub(crate) resample_history: crate::resample::ResampleHistory,
    pub bus: BusId,
    pub priority: u8,
    pub protected: bool,
    pub(crate) evicted_voice: Option<VoiceId>,
    pub volume: f32,
    pub volume_fade: FadeState,
    pub ducking_fade: FadeState,
    pub ducking_sample: u64,
    pub(crate) gain_automation: crate::AutomationCurve,
    pub(crate) pan_automation: crate::AutomationCurve,
    pub(crate) transpose_automation: crate::AutomationCurve,
    pub playback_rate: f32,
    pub(crate) tape: FadeState,
    pub pan: f32,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub state: VoiceState,
    pub fade: FadeState,
    pub(crate) seek_ramp: FadeState,
    pub(crate) transition_out: bool,
    pub(crate) pending_seek: Option<playhead::PendingSeek>,
    pub(crate) start_at: Option<crate::ScheduledTime>,
    pub(crate) pending_stop: Option<stop::PendingStop>,
    pub spatial: Option<SpatialParams>,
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
    Midi(Box<crate::midi::sampler::Sampler>),
    Oscillator(crate::voice::oscillator::Oscillator),
    Graph(Box<crate::source_graph::runtime::replacement::GraphVoice>),
    Granular(Box<crate::voice::granular::Granulator>),
    Buffer(Arc<[f32]>),
    Stream(StreamingVoiceSource),
}

#[derive(Debug)]
pub struct MixerEngine {
    command_position: crate::command_capture::receipt::RenderPosition,
    reverb_zones: Box<crate::PreparedReverbZones>,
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
    render_limits: RenderLimits,
    output_sample_rate: u32,
    mix_layout: Arc<crate::SpeakerLayout>,
    render_scratch: RenderScratch,
    spatial_voices: Box<[crate::spatial::voice::SpatialVoiceState]>,
    voice_ranking: Vec<(usize, f32)>,
    spatializer: crate::spatial::hrtf::Spatializer,
    diagnostics: AudioDiagnostics,
    reclaimer: Reclaimer,
    local_reclaim_rx: Option<ReclaimReceiver>,
    default_speed_of_sound: f32,
    delivery: Option<crate::voice::monitor::delivery::DeliveryQueue>,
}

#[derive(Debug, Default)]
struct RenderScratch {
    speaker_output: Option<crate::spatial::speaker_output::SpeakerOutput>,
    sidechain_inputs: crate::voice::sidechain::SidechainInputs,
    effect_modulation: crate::voice::modulation::block::ModulationBlock,
    resample: crate::resample::ResampleScratch,
    decoded: Vec<f32>,
    channel_matched: Vec<f32>,
    soundfield_decoded: Vec<f32>,
    processed: Vec<f32>,
    pre_fader: Vec<f32>,
    playback_rate_source: Vec<f32>,
    playback_rates: Vec<f64>,
    tape_gains: Vec<f32>,
    transpositions: Vec<f32>,
    send_gains: Vec<[f32; reverb_zones::MAX_ROUTE_SENDS]>,
    send_modulated: [bool; reverb_zones::MAX_ROUTE_SENDS],
    send_buffer: Vec<f32>,
}

impl RenderScratch {
    fn prepare(&mut self, limits: RenderLimits) {
        self.sidechain_inputs.reserve(limits.max_frames);
        self.effect_modulation.reserve(limits.max_frames);
        reserve_vec_capacity(&mut self.decoded, limits.decoded_capacity());
        let source_capacity = limits.sample_capacity().max(limits.max_frames * 4);
        reserve_vec_capacity(&mut self.channel_matched, source_capacity);
        reserve_vec_capacity(&mut self.soundfield_decoded, source_capacity);
        reserve_vec_capacity(&mut self.processed, limits.sample_capacity());
        reserve_vec_capacity(&mut self.pre_fader, limits.sample_capacity());
        reserve_vec_capacity(&mut self.playback_rate_source, source_capacity);
        reserve_vec_capacity(&mut self.playback_rates, limits.max_frames);
        reserve_vec_capacity(&mut self.tape_gains, limits.max_frames);
        reserve_vec_capacity(&mut self.transpositions, limits.max_frames);
        self.playback_rates.clear();
        reserve_vec_capacity(&mut self.send_gains, limits.max_frames);
        reserve_vec_capacity(&mut self.send_buffer, limits.sample_capacity());
        self.playback_rate_source.clear();
        self.clear();
    }

    fn clear(&mut self) {
        self.decoded.clear();
        self.channel_matched.clear();
        self.soundfield_decoded.clear();
        self.processed.clear();
        self.pre_fader.clear();
        self.send_gains.clear();
        self.send_modulated.fill(false);
        self.send_buffer.clear();
    }
}

impl MixerEngine {
    pub(crate) fn apply_runtime_update(
        &mut self,
        receiver: &mut crate::transport::RuntimeReceiver,
        mut update: Box<crate::transport::RuntimeUpdate>,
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

    /// Build standalone mixer state. Reclaimed payloads remain queued until
    /// `drain_reclaims` is called or the mixer is dropped off the audio thread.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_from_config(config: &AudioConfig) -> Self {
        let diagnostics = AudioDiagnostics::default();
        Self::new_with_diagnostics(config, diagnostics)
    }

    pub(crate) fn new_with_diagnostics(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
    ) -> Self {
        let (reclaim_tx, reclaim_rx) = reclaim_channel(config.virtual_voices as usize);
        Self::build(config, diagnostics, reclaim_tx, Some(reclaim_rx))
    }

    pub(crate) fn new_realtime(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: ReclaimSender,
    ) -> Self {
        Self::build(config, diagnostics, reclaim_tx, None)
    }

    fn build(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: ReclaimSender,
        local_reclaim_rx: Option<ReclaimReceiver>,
    ) -> Self {
        let mix_layout = Arc::new(config.resolved_mix_layout(2));
        let limits = RenderLimits::new(config.buffer_size as usize, mix_layout.channels());
        let master_id = BusId(0);
        let graph =
            Box::new(BusGraph::from_config(config, &limits).expect("validated audio bus graph"));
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
            active_voices: VoiceTable::new(virtual_voices),
            scheduled_voices: ScheduledTable::new(virtual_voices),
            voice_ranking: Vec::with_capacity(virtual_voices),
            render_limits: limits,
            output_sample_rate: config.sample_rate,
            mix_layout,
            render_scratch: RenderScratch::default(),
            spatial_voices: (0..physical_voices.clamp(1, 256))
                .map(|_| {
                    crate::spatial::voice::SpatialVoiceState::new(
                        config.spatializer,
                        config.sample_rate,
                    )
                })
                .collect(),
            spatializer: config.spatializer,
            diagnostics: diagnostics.clone(),
            reclaimer: Reclaimer::new(reclaim_tx, virtual_voices, diagnostics),
            local_reclaim_rx,
            default_speed_of_sound: config.speed_of_sound,
            delivery: None,
        };
        state.prepare_render(limits, config.sample_rate);
        state
    }

    pub fn find_bus_mut(&mut self, id: BusId) -> Option<&mut Bus> {
        self.graph.find_bus_mut(id)
    }

    /// Allocate every callback buffer for the accepted source and output shape.
    /// Later renders split oversized frame counts into chunks of `max_frames`.
    pub fn prepare_render(&mut self, limits: RenderLimits, sample_rate: u32) {
        crate::resample::prepare_resampling();
        let limits = limits.normalized();
        if self.mix_layout.channels() != limits.out_channels {
            self.mix_layout = Arc::new(
                crate::SpeakerLayout::for_channels(limits.out_channels as u16)
                    .expect("bounded mixer channels"),
            );
        }
        if sample_rate != self.output_sample_rate {
            for spatial in &mut self.spatial_voices {
                *spatial =
                    crate::spatial::voice::SpatialVoiceState::new(self.spatializer, sample_rate);
            }
        }
        self.graph.prepare(limits, sample_rate);
        self.render_scratch.prepare(limits);
        self.render_scratch.speaker_output =
            crate::spatial::speaker_output::SpeakerOutput::new(&self.mix_layout);
        self.render_limits = limits;
        self.output_sample_rate = sample_rate.max(1);
    }

    pub(crate) fn render_resources(&self) -> crate::mixer::control::RenderResources {
        crate::mixer::control::RenderResources {
            meters: self
                .graph
                .buses
                .iter()
                .map(|bus| Arc::clone(&bus.meter))
                .collect(),
            limits: self.render_limits,
            mix_layout: Arc::clone(&self.mix_layout),
            sample_rate: self.output_sample_rate,
        }
    }

    pub fn render_limits(&self) -> RenderLimits {
        self.render_limits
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

    pub(crate) fn defer_publications(
        &mut self,
        queue: crate::voice::monitor::delivery::DeliveryQueue,
    ) {
        self.delivery = Some(queue);
    }

    pub fn advance_clock(&self, frames: u64) {
        self.clock.advance(frames);
    }

    pub(crate) fn can_accept_command(&mut self) -> bool {
        self.reclaimer.prepare_command()
    }

    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    pub(crate) fn reclaim_command(
        &mut self,
        mut command: crate::AudioCommand,
    ) -> Result<(), crate::AudioCommand> {
        if !self.can_accept_command() {
            return Err(command);
        }
        if let Some(queue) = &self.delivery {
            command.route_delivery(queue.clone());
        }
        command.report_retired(crate::PlaybackState::Stopped, self.clock.current_samples());
        self.reclaimer.defer(Reclaim::Command(command));
        Ok(())
    }

    pub(crate) fn reset_runtime_generation(&mut self) {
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

fn reserve_vec_capacity<T>(vec: &mut Vec<T>, capacity: usize) {
    if vec.capacity() < capacity {
        vec.reserve_exact(capacity - vec.len());
    }
}

mod commands;
mod effects;
pub(crate) mod playhead;
mod render;
pub(crate) mod reverb_zones;
pub(crate) mod stop;

#[cfg(test)]
#[path = "../tests/mixer/state/mod.rs"]
mod tests;
