use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use acacia_ecs::Resource;

use crate::clock::DspClock;
use crate::command::{AudioCommand, SpatialParams};
use crate::config::{db_to_linear, AudioConfig};
use crate::mixer::bus::Bus;
use crate::spatial::doppler::doppler_pitch;
use crate::spatial::panning::{compute_pan_angle, constant_power_pan};
use crate::spatial::ListenerState;
use crate::voice::fade::FadeState;
use crate::voice::source::VoiceState;
use crate::voice::stream::{StreamingReadStatus, StreamingVoiceSource};
use crate::{BusId, VoiceId};

/// A voice that is waiting for a specific DSP clock sample before starting playback.
#[derive(Debug, Clone)]
pub struct ScheduledVoice {
    pub dsp_sample: u64,
    pub command: AudioCommand,
}

/// Per-voice render state held by the mixer on the audio thread.
/// Contains everything needed to decode and spatialize a single voice.
#[derive(Debug)]
pub struct ActiveVoice {
    pub id: VoiceId,
    pub sample_source: VoiceSampleSource,
    pub clip_sample_rate: u32,
    pub clip_channels: u16,
    pub playback_position: usize,
    pub resample_phase: f64,
    pub bus: BusId,
    pub volume: f32,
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
    /// Speed of sound in m/s used by the per-voice doppler pitch shift.
    pub speed_of_sound: f32,
    pub clock: Arc<DspClock>,
    pub active_voices: HashMap<VoiceId, ActiveVoice>,
    /// Voices waiting for a specific DSP sample before starting playback.
    /// Kept sorted by `dsp_sample` ascending.
    pub scheduled_voices: Vec<ScheduledVoice>,
    render_scratch: RenderScratch,
}

#[derive(Debug, Default)]
struct RenderScratch {
    voice_ids: Vec<VoiceId>,
    finished_voices: Vec<VoiceId>,
    decoded: Vec<f32>,
    channel_matched: Vec<f32>,
    processed: Vec<f32>,
}

impl RenderScratch {
    fn reserve_for_voice_count(&mut self, voice_count: usize) {
        reserve_vec_capacity(&mut self.voice_ids, voice_count);
        reserve_vec_capacity(&mut self.finished_voices, voice_count);
    }

    fn prepare_for_voice_count(&mut self, voice_count: usize) {
        self.voice_ids.clear();
        self.finished_voices.clear();
        self.reserve_for_voice_count(voice_count);
    }

    fn reserve_for_voice_samples(&mut self, requirements: VoiceBufferRequirements) {
        reserve_vec_capacity(&mut self.decoded, requirements.decoded_samples);
        reserve_vec_capacity(
            &mut self.channel_matched,
            requirements.channel_matched_samples,
        );
        reserve_vec_capacity(&mut self.processed, requirements.processed_samples);
    }

    fn prepare_for_voice_samples(&mut self, requirements: VoiceBufferRequirements) {
        self.decoded.clear();
        self.channel_matched.clear();
        self.processed.clear();
        self.reserve_for_voice_samples(requirements);
    }

    fn prepare_for_stream_samples(&mut self) {
        self.decoded.clear();
        self.channel_matched.clear();
        self.processed.clear();
    }
}

impl AudioMixerState {
    /// Build mixer state from config. Master bus at BusId(0),
    /// sub-buses from config with sequential IDs starting at 1.
    pub fn new_from_config(config: &AudioConfig) -> Self {
        let buffer_size = config.buffer_size as usize * 2; // stereo interleaved
        let master_id = BusId(0);
        let mut buses = vec![Bus::new(master_id, "Master".into(), None, buffer_size)];
        let mut sub_bus_ids = Vec::new();

        for (i, bus_config) in config.buses.iter().enumerate() {
            let id = BusId((i + 1) as u32);
            let mut bus = Bus::new(id, bus_config.name.clone(), Some(master_id), buffer_size);
            bus.volume = db_to_linear(bus_config.volume_db);
            buses[0].children.push(id);
            sub_bus_ids.push(id);
            buses.push(bus);
        }

        Self {
            buses,
            master_id,
            sub_bus_ids,
            listener: ListenerState::default(),
            master_volume: 1.0,
            speed_of_sound: config.speed_of_sound,
            clock: Arc::new(DspClock::new(config.sample_rate)),
            active_voices: HashMap::new(),
            scheduled_voices: Vec::new(),
            render_scratch: RenderScratch::default(),
        }
    }

    pub fn find_bus_mut(&mut self, id: BusId) -> Option<&mut Bus> {
        self.buses.iter_mut().find(|b| b.id == id)
    }

    /// Pre-allocate mixer storage for a known realtime callback shape.
    ///
    /// This keeps bus buffers, per-callback scratch, and the current
    /// active/scheduled voice containers from growing while rendering callbacks
    /// up to `max_frames` x `channels`, assuming active and scheduled voice
    /// formats do not exceed those present when this method is called.
    ///
    /// Remaining realtime risk: `active_voices` is still a `HashMap`, and audio
    /// commands can introduce new clips with larger channel/sample-rate/pitch
    /// requirements after warmup. Those cases may still allocate in the
    /// callback until the mixer is replaced with a fixed-capacity voice table.
    pub fn prepare_render(
        &mut self,
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
        max_active_voices: usize,
    ) {
        let sample_count = max_frames.saturating_mul(channels);
        for bus in &mut self.buses {
            reserve_vec_capacity(&mut bus.mix_buffer, sample_count);
            bus.mix_buffer.resize(sample_count, 0.0);
        }

        let voice_capacity = max_active_voices.max(self.active_voices.len()).max(
            self.active_voices
                .len()
                .saturating_add(self.scheduled_voices.len()),
        );
        reserve_hash_map_capacity(&mut self.active_voices, voice_capacity);
        reserve_vec_capacity(&mut self.scheduled_voices, voice_capacity);
        self.render_scratch.reserve_for_voice_count(voice_capacity);

        let mut requirements = VoiceBufferRequirements {
            channel_matched_samples: sample_count,
            processed_samples: sample_count,
            ..VoiceBufferRequirements::default()
        };
        for voice in self.active_voices.values() {
            requirements.include(voice_buffer_requirements(
                VoiceBufferSource::new(
                    voice.clip_sample_rate,
                    voice.clip_channels,
                    voice.pitch,
                    voice.spatial.is_some(),
                ),
                max_frames,
                channels,
                sample_rate,
                sample_count,
            ));
        }
        for scheduled in &self.scheduled_voices {
            requirements.include(command_buffer_requirements(
                &scheduled.command,
                max_frames,
                channels,
                sample_rate,
                sample_count,
            ));
        }
        self.render_scratch.reserve_for_voice_samples(requirements);
    }

    /// Apply a command to the mixer state.
    pub fn apply_command(&mut self, cmd: AudioCommand) {
        match cmd {
            AudioCommand::PlayVoice {
                voice_id,
                bus,
                clip_data,
                clip_sample_rate,
                clip_channels,
                start_frame,
                fade_in_samples,
                volume,
                pitch,
                pan,
                looping,
                spatial,
                ..
            } => {
                let voice = new_active_voice(ActiveVoiceParams {
                    id: voice_id,
                    bus,
                    sample_source: VoiceSampleSource::Buffer(clip_data),
                    clip_sample_rate,
                    clip_channels,
                    start_frame,
                    fade_in_samples,
                    volume,
                    pitch,
                    pan,
                    looping,
                    spatial,
                });
                self.active_voices.insert(voice_id, voice);
            }
            AudioCommand::PlayStream {
                voice_id,
                stream,
                bus,
                fade_in_samples,
                volume,
                pitch,
                pan,
                spatial,
                ..
            } => {
                let Some(stream) = stream.claim() else {
                    return;
                };
                let clip_sample_rate = stream.sample_rate();
                let clip_channels = stream.channels();
                let voice = new_active_voice(ActiveVoiceParams {
                    id: voice_id,
                    bus,
                    sample_source: VoiceSampleSource::Stream(stream),
                    clip_sample_rate,
                    clip_channels,
                    start_frame: 0,
                    fade_in_samples,
                    volume,
                    pitch,
                    pan,
                    looping: false,
                    spatial,
                });
                self.active_voices.insert(voice_id, voice);
            }
            AudioCommand::StopVoice { voice_id, fade_ms } => {
                if fade_ms == 0 {
                    self.active_voices.remove(&voice_id);
                } else if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    let sample_rate = voice.clip_sample_rate;
                    let duration_samples = (sample_rate as u64 * fade_ms as u64 / 1000) as u32;
                    voice.fade = FadeState::new_fade_out(duration_samples);
                    voice.state = VoiceState::Stopping;
                }
            }
            AudioCommand::PauseVoice { voice_id } => {
                if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    voice.state = VoiceState::Paused;
                }
            }
            AudioCommand::ResumeVoice { voice_id } => {
                if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    if voice.state == VoiceState::Paused {
                        voice.state = VoiceState::Playing;
                    }
                }
            }
            AudioCommand::SetVoiceVolume {
                voice_id, volume, ..
            } => {
                if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    voice.volume = volume;
                }
            }
            AudioCommand::SetVoicePitch { voice_id, pitch } => {
                if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    voice.pitch = pitch;
                }
            }
            AudioCommand::SetVoicePan { voice_id, pan } => {
                if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    voice.pan = pan;
                }
            }
            AudioCommand::SetVoiceSpatial { voice_id, spatial } => {
                if let Some(voice) = self.active_voices.get_mut(&voice_id) {
                    voice.spatial = Some(spatial);
                }
            }
            AudioCommand::SetBusVolume { bus_id, volume, .. } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.volume = volume;
                }
            }
            AudioCommand::SetBusMute { bus_id, muted } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.muted = muted;
                }
            }
            AudioCommand::SetBusPause { bus_id, paused } => {
                if let Some(bus) = self.find_bus_mut(bus_id) {
                    bus.paused = paused;
                }
            }
            AudioCommand::SetListenerState {
                position,
                forward,
                up,
                velocity,
            } => {
                self.listener.position = position;
                self.listener.forward = forward;
                self.listener.up = up;
                self.listener.velocity = velocity;
            }
            AudioCommand::SetMasterVolume { volume } => {
                self.master_volume = volume;
            }
            AudioCommand::SetSpeedOfSound { speed } => {
                self.speed_of_sound = speed;
            }
            AudioCommand::SetDspClockPause { paused } => {
                self.clock.set_paused(paused);
            }
            AudioCommand::PlayScheduled { dsp_sample, .. } => {
                let scheduled = ScheduledVoice {
                    dsp_sample,
                    command: cmd,
                };
                // Insert sorted by dsp_sample ascending.
                let pos = self
                    .scheduled_voices
                    .partition_point(|s| s.dsp_sample <= dsp_sample);
                self.scheduled_voices.insert(pos, scheduled);
            }
        }
    }

    /// Dispatch any scheduled voices whose target DSP sample has been reached.
    pub fn dispatch_scheduled(&mut self) {
        let current = self.clock.current_samples();
        // scheduled_voices is sorted ascending by dsp_sample, so count
        // how many are ready and drain them without allocating a temporary Vec.
        let dispatch_count = self
            .scheduled_voices
            .iter()
            .take_while(|s| s.dsp_sample <= current)
            .count();
        if dispatch_count == 0 {
            return;
        }

        let active_voices = &mut self.active_voices;
        for scheduled in self.scheduled_voices.drain(..dispatch_count) {
            // Convert PlayScheduled into PlayVoice for dispatch.
            if let Some((voice_id, voice)) = active_voice_from_scheduled(scheduled.command) {
                active_voices.insert(voice_id, voice);
            }
        }
    }

    /// Advance the DSP clock by the given number of frames.
    /// A shared handle to the DSP sample clock, for readers on other threads
    /// (e.g. video A/V sync reading the master clock).
    pub fn clock_handle(&self) -> Arc<DspClock> {
        Arc::clone(&self.clock)
    }

    pub fn advance_clock(&self, frames: u64) {
        self.clock.advance(frames);
    }

    /// Render audio into the output buffer.
    ///
    /// For each active voice: decode samples from clip data, apply volume
    /// and spatial processing, mix into target bus buffer. Then sum bus
    /// hierarchy to master and copy to output.
    pub fn render(&mut self, output: &mut [f32], frames: usize, channels: usize, sample_rate: u32) {
        // Dispatch any scheduled voices that are now due.
        self.dispatch_scheduled();

        let sample_count = frames.saturating_mul(channels);
        if sample_count == 0 {
            output.fill(0.0);
            return;
        }

        // 1. Clear all bus mix buffers
        for bus in &mut self.buses {
            // Allocation-free when `prepare_render` covered this callback
            // shape; larger callbacks still grow here instead of underrunning.
            bus.mix_buffer.resize(sample_count, 0.0);
            bus.mix_buffer.fill(0.0);
        }

        // Clone listener state before the loop to avoid double-borrow with active_voices.get_mut()
        let listener = self.listener.clone();
        let speed_of_sound = self.speed_of_sound;
        let master_id = self.master_id;
        let buses = &mut self.buses;
        let active_voices = &mut self.active_voices;
        let scratch = &mut self.render_scratch;
        let shape = RenderCallbackShape {
            frames,
            channels,
            sample_rate,
            sample_count,
        };

        // 2. Render each active voice into reusable scratch, then immediately
        // mix it into the target bus. The scratch buffers grow during warmup
        // and are reused by later callbacks.
        scratch.prepare_for_voice_count(active_voices.len());
        scratch.voice_ids.extend(active_voices.keys().copied());
        scratch.voice_ids.sort_unstable_by_key(|id| id.0);

        for voice_idx in 0..scratch.voice_ids.len() {
            let voice_id = scratch.voice_ids[voice_idx];
            let bus_id = {
                let voice = match active_voices.get_mut(&voice_id) {
                    Some(v) => v,
                    None => continue,
                };

                match render_voice_to_scratch(
                    voice,
                    voice_id,
                    shape,
                    &listener,
                    speed_of_sound,
                    scratch,
                ) {
                    VoiceRenderResult::Rendered(bus_id) => bus_id,
                    VoiceRenderResult::Finished => {
                        scratch.finished_voices.push(voice_id);
                        continue;
                    }
                    VoiceRenderResult::Skipped => continue,
                }
            };

            let bus_idx = buses
                .iter()
                .position(|b| b.id == bus_id)
                .or_else(|| buses.iter().position(|b| b.id == master_id));
            if let Some(idx) = bus_idx {
                mix_add_to_len(&mut buses[idx].mix_buffer, &scratch.processed, sample_count);
            }
        }

        // 3. Process sub-buses: apply volume, handle mute/pause, sum into master
        let master_id = self.master_id;
        for bus_id in self.sub_bus_ids.iter().copied() {
            let bus_idx = match self.buses.iter().position(|b| b.id == bus_id) {
                Some(i) => i,
                None => continue,
            };

            let buf_len = self.buses[bus_idx].mix_buffer.len().min(sample_count);

            if self.buses[bus_idx].paused || self.buses[bus_idx].muted {
                for s in &mut self.buses[bus_idx].mix_buffer[..buf_len] {
                    *s = 0.0;
                }
                continue;
            }

            // Apply bus volume
            let bus_volume = self.buses[bus_idx].volume;
            for s in &mut self.buses[bus_idx].mix_buffer[..buf_len] {
                *s *= bus_volume;
            }

            // Sum sub-bus into master
            let master_idx = match self.buses.iter().position(|b| b.id == master_id) {
                Some(i) => i,
                None => continue,
            };
            let len = buf_len.min(self.buses[master_idx].mix_buffer.len());
            if bus_idx < master_idx {
                let (left, right) = self.buses.split_at_mut(master_idx);
                let sub_bus = &left[bus_idx];
                let master_bus = &mut right[0];
                for (dst, src) in master_bus.mix_buffer[..len]
                    .iter_mut()
                    .zip(sub_bus.mix_buffer[..len].iter())
                {
                    *dst += *src;
                }
            } else if master_idx < bus_idx {
                let (left, right) = self.buses.split_at_mut(bus_idx);
                let master_bus = &mut left[master_idx];
                let sub_bus = &right[0];
                for (dst, src) in master_bus.mix_buffer[..len]
                    .iter_mut()
                    .zip(sub_bus.mix_buffer[..len].iter())
                {
                    *dst += *src;
                }
            }
        }

        // Remove finished voices after render so HashMap iteration snapshots
        // remain stable for the callback.
        for id in &self.render_scratch.finished_voices {
            self.active_voices.remove(id);
        }

        // 4. Apply master volume and copy to output
        let master_idx = self
            .buses
            .iter()
            .position(|b| b.id == self.master_id)
            .unwrap_or(0);
        let master_volume = self.master_volume;
        let copy_len = sample_count
            .min(output.len())
            .min(self.buses[master_idx].mix_buffer.len());
        for (i, out_sample) in output.iter_mut().enumerate() {
            if i < copy_len {
                *out_sample = self.buses[master_idx].mix_buffer[i] * master_volume;
            } else {
                *out_sample = 0.0;
            }
        }
    }
}

impl Resource for AudioMixerState {}

mod render;

use render::*;

#[cfg(test)]
#[path = "../tests/mixer/state/mod.rs"]
mod tests;
