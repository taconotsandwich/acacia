use std::sync::Arc;

use acacia_ecs::Resource;
use crossbeam_channel::Receiver;

use crate::clock::DspClock;
use crate::command::SpatialParams;
use crate::config::{db_to_linear, AudioConfig};
use crate::mixer::bus::Bus;
use crate::mixer::diagnostics::{AudioDiagnostics, AudioDiagnosticsSnapshot};
use crate::mixer::limits::RenderLimits;
use crate::mixer::reclaim::{drain_reclaims, reclaim_channel, Reclaim, Reclaimer};
use crate::mixer::voice_table::{ScheduledTable, VoiceTable};
use crate::spatial::ListenerState;
use crate::voice::fade::FadeState;
use crate::voice::source::VoiceState;
use crate::voice::stream::StreamingVoiceSource;
use crate::{BusId, VoiceId};

/// Per-voice render state held by the mixer on the audio thread.
#[derive(Debug)]
pub struct ActiveVoice {
    pub id: VoiceId,
    pub sample_source: VoiceSampleSource,
    pub clip_sample_rate: u32,
    pub clip_channels: u16,
    pub playback_position: usize,
    pub resample_phase: f64,
    pub bus: BusId,
    pub priority: u8,
    pub volume: f32,
    pub volume_fade: FadeState,
    pub pitch: f32,
    pub pan: f32,
    pub looping: bool,
    pub state: VoiceState,
    pub fade: FadeState,
    pub spatial: Option<SpatialParams>,
}

#[derive(Debug)]
pub enum VoiceSampleSource {
    Buffer(Arc<[f32]>),
    Stream(StreamingVoiceSource),
}

#[derive(Debug)]
pub struct AudioMixerState {
    pub buses: Vec<Bus>,
    pub master_id: BusId,
    pub sub_bus_ids: Vec<BusId>,
    pub listener: ListenerState,
    pub master_volume: f32,
    pub speed_of_sound: f32,
    pub clock: Arc<DspClock>,
    pub active_voices: VoiceTable,
    pub scheduled_voices: ScheduledTable,
    render_limits: RenderLimits,
    output_sample_rate: u32,
    render_scratch: RenderScratch,
    diagnostics: AudioDiagnostics,
    reclaimer: Reclaimer,
    local_reclaim_rx: Option<Receiver<Reclaim>>,
    default_speed_of_sound: f32,
    default_bus_volumes: Box<[f32]>,
}

#[derive(Debug, Default)]
struct RenderScratch {
    decoded: Vec<f32>,
    channel_matched: Vec<f32>,
    processed: Vec<f32>,
}

impl RenderScratch {
    fn prepare(&mut self, limits: RenderLimits) {
        reserve_vec_capacity(&mut self.decoded, limits.decoded_capacity());
        reserve_vec_capacity(&mut self.channel_matched, limits.sample_capacity());
        reserve_vec_capacity(&mut self.processed, limits.sample_capacity());
        self.clear();
    }

    fn clear(&mut self) {
        self.decoded.clear();
        self.channel_matched.clear();
        self.processed.clear();
    }
}

impl AudioMixerState {
    /// Build standalone mixer state. Reclaimed payloads remain queued until
    /// `drain_reclaims` is called or the mixer is dropped off the audio thread.
    pub fn new_from_config(config: &AudioConfig) -> Self {
        let diagnostics = AudioDiagnostics::default();
        Self::new_with_diagnostics(config, diagnostics)
    }

    pub(crate) fn new_with_diagnostics(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
    ) -> Self {
        let (reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
        Self::build(config, diagnostics, reclaim_tx, Some(reclaim_rx))
    }

    pub(crate) fn new_realtime(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: crossbeam_channel::Sender<Reclaim>,
    ) -> Self {
        Self::build(config, diagnostics, reclaim_tx, None)
    }

    fn build(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: crossbeam_channel::Sender<Reclaim>,
        local_reclaim_rx: Option<Receiver<Reclaim>>,
    ) -> Self {
        let limits = RenderLimits::new(config.buffer_size as usize, 2);
        let master_id = BusId(0);
        let mut buses = vec![Bus::new(
            master_id,
            "Master".into(),
            None,
            limits.sample_capacity(),
        )];
        let mut sub_bus_ids = Vec::with_capacity(config.buses.len());

        for (index, bus_config) in config.buses.iter().enumerate() {
            let id = BusId((index + 1) as u32);
            let mut bus = Bus::new(
                id,
                bus_config.name.clone(),
                Some(master_id),
                limits.sample_capacity(),
            );
            bus.volume = db_to_linear(bus_config.volume_db);
            buses[0].children.push(id);
            sub_bus_ids.push(id);
            buses.push(bus);
        }

        let physical_voices = config.physical_voices as usize;
        let default_bus_volumes = buses
            .iter()
            .map(|bus| bus.volume)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let mut state = Self {
            buses,
            master_id,
            sub_bus_ids,
            listener: ListenerState::default(),
            master_volume: 1.0,
            speed_of_sound: config.speed_of_sound,
            clock: Arc::new(DspClock::new(config.sample_rate)),
            active_voices: VoiceTable::new(physical_voices),
            scheduled_voices: ScheduledTable::new(physical_voices),
            render_limits: limits,
            output_sample_rate: config.sample_rate,
            render_scratch: RenderScratch::default(),
            diagnostics: diagnostics.clone(),
            reclaimer: Reclaimer::new(reclaim_tx, physical_voices, diagnostics),
            local_reclaim_rx,
            default_speed_of_sound: config.speed_of_sound,
            default_bus_volumes,
        };
        state.prepare_render(limits, config.sample_rate);
        state
    }

    pub fn find_bus_mut(&mut self, id: BusId) -> Option<&mut Bus> {
        self.buses.iter_mut().find(|bus| bus.id == id)
    }

    /// Allocate every callback buffer for the accepted source and output shape.
    /// Later renders split oversized frame counts into chunks of `max_frames`.
    pub fn prepare_render(&mut self, limits: RenderLimits, sample_rate: u32) {
        let limits = limits.normalized();
        let sample_count = limits.sample_capacity();
        for bus in &mut self.buses {
            reserve_vec_capacity(&mut bus.mix_buffer, sample_count);
            bus.mix_buffer.resize(sample_count, 0.0);
        }
        self.render_scratch.prepare(limits);
        self.render_limits = limits;
        self.output_sample_rate = sample_rate.max(1);
    }

    pub fn render_limits(&self) -> RenderLimits {
        self.render_limits
    }

    pub fn diagnostics(&self) -> AudioDiagnosticsSnapshot {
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

    pub(crate) fn can_accept_command(&mut self) -> bool {
        self.reclaimer.prepare_command()
    }

    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    pub(crate) fn reclaim_command(
        &mut self,
        command: crate::AudioCommand,
    ) -> Result<(), crate::AudioCommand> {
        if !self.can_accept_command() {
            return Err(command);
        }
        self.reclaimer.defer(Reclaim::Command(command));
        Ok(())
    }

    pub(crate) fn reset_runtime_generation(&mut self) {
        self.reclaimer.retry_pending();
        let reclaimer = &mut self.reclaimer;
        self.active_voices
            .drain(|voice| reclaimer.defer(Reclaim::Voice(voice)));
        self.scheduled_voices
            .drain(|scheduled| reclaimer.defer(Reclaim::Voice(scheduled.voice)));
        self.master_volume = 1.0;
        self.speed_of_sound = self.default_speed_of_sound;
        self.listener = ListenerState::default();
        self.clock.set_paused(false);
        for (bus, default_volume) in self.buses.iter_mut().zip(&self.default_bus_volumes) {
            bus.volume = *default_volume;
            bus.muted = false;
            bus.paused = false;
        }
    }
}

impl Resource for AudioMixerState {}

fn reserve_vec_capacity<T>(vec: &mut Vec<T>, capacity: usize) {
    if vec.capacity() < capacity {
        vec.reserve_exact(capacity - vec.len());
    }
}

mod commands;
mod render;

#[cfg(test)]
#[path = "../tests/mixer/state/mod.rs"]
mod tests;
