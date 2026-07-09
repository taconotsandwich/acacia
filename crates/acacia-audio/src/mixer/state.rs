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
use crate::{BusId, VoiceId};

/// A voice that is waiting for a specific DSP clock sample before starting playback.
#[derive(Debug, Clone)]
pub struct ScheduledVoice {
    pub dsp_sample: u64,
    pub command: AudioCommand,
}

/// Per-voice render state held by the mixer on the audio thread.
/// Contains everything needed to decode and spatialize a single voice.
#[derive(Debug, Clone)]
pub struct ActiveVoice {
    pub id: VoiceId,
    pub clip_data: Arc<[f32]>,
    pub clip_sample_rate: u32,
    pub clip_channels: u16,
    pub playback_position: usize,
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
    resampled: Vec<f32>,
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
        reserve_vec_capacity(&mut self.resampled, requirements.resampled_samples);
        reserve_vec_capacity(
            &mut self.channel_matched,
            requirements.channel_matched_samples,
        );
        reserve_vec_capacity(&mut self.processed, requirements.processed_samples);
    }

    fn prepare_for_voice_samples(&mut self, requirements: VoiceBufferRequirements) {
        self.decoded.clear();
        self.resampled.clear();
        self.channel_matched.clear();
        self.processed.clear();
        self.reserve_for_voice_samples(requirements);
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
            processed_samples: sample_count,
            ..VoiceBufferRequirements::default()
        };
        for voice in self.active_voices.values() {
            requirements.include(voice_buffer_requirements(
                voice.clip_sample_rate,
                voice.clip_channels,
                voice.pitch,
                voice.spatial.is_some(),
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

    #[cfg(test)]
    fn render_scratch_stats(&self) -> RenderScratchStats {
        RenderScratchStats {
            bus_buffer_capacities: self.buses.iter().map(|b| b.mix_buffer.capacity()).collect(),
            active_voices_capacity: self.active_voices.capacity(),
            scheduled_voices_capacity: self.scheduled_voices.capacity(),
            voice_ids_capacity: self.render_scratch.voice_ids.capacity(),
            finished_voices_capacity: self.render_scratch.finished_voices.capacity(),
            decoded_capacity: self.render_scratch.decoded.capacity(),
            resampled_capacity: self.render_scratch.resampled.capacity(),
            channel_matched_capacity: self.render_scratch.channel_matched.capacity(),
            processed_capacity: self.render_scratch.processed.capacity(),
        }
    }
}

impl Resource for AudioMixerState {}

enum VoiceRenderResult {
    Rendered(BusId),
    Finished,
    Skipped,
}

#[derive(Clone, Copy, Debug, Default)]
struct VoiceBufferRequirements {
    decoded_samples: usize,
    resampled_samples: usize,
    channel_matched_samples: usize,
    processed_samples: usize,
}

impl VoiceBufferRequirements {
    fn include(&mut self, other: Self) {
        self.decoded_samples = self.decoded_samples.max(other.decoded_samples);
        self.resampled_samples = self.resampled_samples.max(other.resampled_samples);
        self.channel_matched_samples = self
            .channel_matched_samples
            .max(other.channel_matched_samples);
        self.processed_samples = self.processed_samples.max(other.processed_samples);
    }
}

struct ActiveVoiceParams {
    id: VoiceId,
    bus: BusId,
    clip_data: Arc<[f32]>,
    clip_sample_rate: u32,
    clip_channels: u16,
    start_frame: u64,
    fade_in_samples: u32,
    volume: f32,
    pitch: f32,
    pan: f32,
    looping: bool,
    spatial: Option<SpatialParams>,
}

#[derive(Clone, Copy)]
struct RenderCallbackShape {
    frames: usize,
    channels: usize,
    sample_rate: u32,
    sample_count: usize,
}

fn reserve_vec_capacity<T>(vec: &mut Vec<T>, capacity: usize) {
    if vec.capacity() < capacity {
        vec.reserve(capacity - vec.len());
    }
}

fn reserve_hash_map_capacity<K: Eq + Hash, V>(map: &mut HashMap<K, V>, capacity: usize) {
    if map.capacity() < capacity {
        map.reserve(capacity.saturating_sub(map.len()));
    }
}

fn pan_balance_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    if pan < 0.0 {
        (1.0, 1.0 + pan)
    } else {
        (1.0 - pan, 1.0)
    }
}

fn new_active_voice(params: ActiveVoiceParams) -> ActiveVoice {
    ActiveVoice {
        id: params.id,
        clip_data: params.clip_data,
        clip_sample_rate: params.clip_sample_rate,
        clip_channels: params.clip_channels,
        playback_position: (params.start_frame as usize)
            .saturating_mul(params.clip_channels as usize),
        bus: params.bus,
        volume: params.volume,
        pitch: params.pitch,
        pan: params.pan,
        looping: params.looping,
        state: VoiceState::Playing,
        fade: FadeState::new_fade_in(params.fade_in_samples),
        spatial: params.spatial,
    }
}

fn active_voice_from_scheduled(command: AudioCommand) -> Option<(VoiceId, ActiveVoice)> {
    if let AudioCommand::PlayScheduled {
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
    } = command
    {
        let voice = new_active_voice(ActiveVoiceParams {
            id: voice_id,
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
        });
        Some((voice_id, voice))
    } else {
        None
    }
}

fn render_voice_to_scratch(
    voice: &mut ActiveVoice,
    voice_id: VoiceId,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
) -> VoiceRenderResult {
    if voice.state == VoiceState::Paused || voice.state == VoiceState::Inactive {
        return VoiceRenderResult::Skipped;
    }

    let clip_channels = voice.clip_channels as usize;
    if clip_channels == 0 {
        return VoiceRenderResult::Skipped;
    }
    if voice.clip_data.len() / clip_channels == 0 {
        return VoiceRenderResult::Finished;
    }

    // Determine how many source frames we need to decode.
    // Account for pitch: higher pitch = consume more source frames.
    // Spatial voices fold the doppler pitch shift in here so it feeds both the
    // source-frame count and the effective resample rate in lockstep. The shift
    // is clamped to [0.5, 2.0] by `doppler_pitch`.
    let doppler = match &voice.spatial {
        Some(sp) => doppler_pitch(
            sp.position,
            sp.velocity,
            listener.position,
            listener.velocity,
            speed_of_sound,
        ),
        None => 1.0,
    };
    let pitch = (voice.pitch * doppler).max(0.01);
    let source_frames_needed =
        if voice.clip_sample_rate == shape.sample_rate && (pitch - 1.0).abs() < 0.001 {
            shape.frames
        } else {
            let rate_ratio = voice.clip_sample_rate as f64 / shape.sample_rate as f64;
            ((shape.frames as f64) * rate_ratio * pitch as f64).ceil() as usize
        };
    let effective_src_rate = effective_source_rate(voice.clip_sample_rate, pitch);
    scratch.prepare_for_voice_samples(buffer_requirements_for_shape(
        source_frames_needed,
        clip_channels,
        effective_src_rate,
        shape.channels,
        shape.sample_rate,
        shape.sample_count,
    ));

    // Decode: read samples from the clip buffer at the current playback position.
    let mut pos = voice.playback_position;
    let mut frames_decoded = 0;

    while frames_decoded < source_frames_needed {
        if pos >= voice.clip_data.len() {
            if voice.looping {
                pos = 0;
            } else {
                break;
            }
        }
        let remaining_in_clip = voice.clip_data.len() - pos;
        let needed_samples = (source_frames_needed - frames_decoded) * clip_channels;
        let to_copy = remaining_in_clip.min(needed_samples);
        scratch
            .decoded
            .extend_from_slice(&voice.clip_data[pos..pos + to_copy]);
        pos += to_copy;
        frames_decoded += to_copy / clip_channels;
    }

    voice.playback_position = pos;

    // If we decoded nothing and not looping, voice is finished.
    if scratch.decoded.is_empty() {
        return VoiceRenderResult::Finished;
    }

    // Resample if source sample rate differs from output or pitch != 1.0.
    let channel_input = if effective_src_rate == shape.sample_rate {
        &scratch.decoded
    } else {
        resample_into(
            &scratch.decoded,
            voice.clip_channels,
            effective_src_rate,
            shape.sample_rate,
            &mut scratch.resampled,
        );
        &scratch.resampled
    };

    match_channels_into(
        channel_input,
        clip_channels,
        shape.channels,
        &mut scratch.channel_matched,
    );

    // Apply volume and spatial processing.
    let voice_volume = voice.volume;
    scratch.processed.resize(shape.sample_count, 0.0);

    if shape.channels == 2 {
        // Compute spatial gain and panning.
        let (attenuation, mut left_gain, mut right_gain) = if let Some(sp) = &voice.spatial {
            let distance = (sp.position - listener.position).length();
            let atten = sp
                .attenuation_model
                .evaluate(distance, sp.min_distance, sp.max_distance);
            let angle = compute_pan_angle(
                sp.position,
                listener.position,
                listener.forward,
                listener.up,
            );
            let (l, r) = constant_power_pan(angle);
            (atten, l, r)
        } else {
            // Non-spatial: use manual pan value.
            let angle = voice.pan * std::f32::consts::FRAC_PI_2;
            let (l, r) = constant_power_pan(angle);
            (1.0, l, r)
        };
        if voice.spatial.is_some() {
            let (pan_left, pan_right) = pan_balance_gains(voice.pan);
            left_gain *= pan_left;
            right_gain *= pan_right;
        }

        let frames_available = scratch.channel_matched.len().min(shape.sample_count) / 2;
        for i in 0..frames_available {
            let fade_gain = voice.fade.advance();
            let gain = voice_volume * attenuation * fade_gain;
            let left = scratch.channel_matched[i * 2] * gain * left_gain;
            let right = scratch.channel_matched[i * 2 + 1] * gain * right_gain;
            scratch.processed[i * 2] = left;
            scratch.processed[i * 2 + 1] = right;
        }
    } else {
        // Mono output.
        let attenuation = if let Some(sp) = &voice.spatial {
            let distance = (sp.position - listener.position).length();
            sp.attenuation_model
                .evaluate(distance, sp.min_distance, sp.max_distance)
        } else {
            1.0
        };

        let samples_available = scratch.channel_matched.len().min(shape.sample_count);
        let frames_available = samples_available / shape.channels;
        for frame in 0..frames_available {
            let fade_gain = voice.fade.advance();
            let gain = voice_volume * attenuation * fade_gain;
            let start = frame * shape.channels;
            let end = start + shape.channels;
            for sample_index in start..end {
                scratch.processed[sample_index] = scratch.channel_matched[sample_index] * gain;
            }
        }
    }

    // Check if voice finished fading out.
    if voice.state == VoiceState::Stopping && voice.fade.is_complete() {
        scratch.finished_voices.push(voice_id);
    }

    VoiceRenderResult::Rendered(voice.bus)
}

fn command_buffer_requirements(
    command: &AudioCommand,
    frames: usize,
    channels: usize,
    sample_rate: u32,
    sample_count: usize,
) -> VoiceBufferRequirements {
    match command {
        AudioCommand::PlayVoice {
            clip_sample_rate,
            clip_channels,
            pitch,
            spatial,
            ..
        }
        | AudioCommand::PlayScheduled {
            clip_sample_rate,
            clip_channels,
            pitch,
            spatial,
            ..
        } => voice_buffer_requirements(
            *clip_sample_rate,
            *clip_channels,
            *pitch,
            spatial.is_some(),
            frames,
            channels,
            sample_rate,
            sample_count,
        ),
        _ => VoiceBufferRequirements::default(),
    }
}

fn voice_buffer_requirements(
    clip_sample_rate: u32,
    clip_channels: u16,
    pitch: f32,
    spatial: bool,
    frames: usize,
    channels: usize,
    sample_rate: u32,
    sample_count: usize,
) -> VoiceBufferRequirements {
    let clip_channels = clip_channels as usize;
    if clip_channels == 0 || channels == 0 || frames == 0 {
        return VoiceBufferRequirements::default();
    }

    // Spatial voices gain a runtime doppler pitch shift that `doppler_pitch`
    // clamps to at most 2.0, so reserve exactly 2x pitch headroom for them.
    let pitch = if spatial { pitch * 2.0 } else { pitch };
    let pitch = pitch.max(0.01);
    let source_frames_needed = if clip_sample_rate == sample_rate && (pitch - 1.0).abs() < 0.001 {
        frames
    } else {
        let rate_ratio = clip_sample_rate as f64 / sample_rate as f64;
        ((frames as f64) * rate_ratio * pitch as f64).ceil() as usize
    };
    buffer_requirements_for_shape(
        source_frames_needed,
        clip_channels,
        effective_source_rate(clip_sample_rate, pitch),
        channels,
        sample_rate,
        sample_count,
    )
}

fn buffer_requirements_for_shape(
    source_frames: usize,
    clip_channels: usize,
    effective_src_rate: u32,
    output_channels: usize,
    output_sample_rate: u32,
    output_samples: usize,
) -> VoiceBufferRequirements {
    let decoded_samples = source_frames.saturating_mul(clip_channels);
    let resampled_frames = if effective_src_rate == output_sample_rate {
        source_frames
    } else {
        resampled_frame_count(source_frames, effective_src_rate, output_sample_rate)
    };
    let resampled_samples = if effective_src_rate == output_sample_rate {
        0
    } else {
        resampled_frames.saturating_mul(clip_channels)
    };
    let channel_input_frames = if effective_src_rate == output_sample_rate {
        source_frames
    } else {
        resampled_frames
    };

    VoiceBufferRequirements {
        decoded_samples,
        resampled_samples,
        channel_matched_samples: channel_input_frames.saturating_mul(output_channels),
        processed_samples: output_samples,
    }
}

fn effective_source_rate(clip_sample_rate: u32, pitch: f32) -> u32 {
    ((clip_sample_rate as f64 * pitch as f64) as u32).max(1)
}

fn resampled_frame_count(src_frames: usize, src_rate: u32, dst_rate: u32) -> usize {
    if src_frames == 0 || src_rate == 0 || dst_rate == 0 {
        return 0;
    }
    ((src_frames as f64 * dst_rate as f64) / src_rate as f64).ceil() as usize
}

fn resample_into(
    input: &[f32],
    channels: u16,
    src_rate: u32,
    dst_rate: u32,
    output: &mut Vec<f32>,
) {
    output.clear();

    if input.is_empty() || channels == 0 {
        return;
    }
    if src_rate == dst_rate {
        output.extend_from_slice(input);
        return;
    }

    let ch = channels as usize;
    let src_frames = input.len() / ch;
    if src_frames == 0 {
        return;
    }

    let dst_frames = resampled_frame_count(src_frames, src_rate, dst_rate);
    output.resize(dst_frames * ch, 0.0);

    let ratio = src_rate as f64 / dst_rate as f64;

    for dst_frame in 0..dst_frames {
        let src_pos = dst_frame as f64 * ratio;
        let src_frame_0 = src_pos.floor() as usize;
        let frac = (src_pos - src_frame_0 as f64) as f32;
        let src_frame_1 = (src_frame_0 + 1).min(src_frames - 1);

        for c in 0..ch {
            let s0 = input[src_frame_0 * ch + c];
            let s1 = input[src_frame_1 * ch + c];
            output[dst_frame * ch + c] = s0 + frac * (s1 - s0);
        }
    }
}

fn match_channels_into(
    input: &[f32],
    input_channels: usize,
    output_channels: usize,
    output: &mut Vec<f32>,
) {
    output.clear();

    if input_channels == 0 || output_channels == 0 || input.is_empty() {
        return;
    }

    if input_channels == output_channels {
        output.extend_from_slice(input);
        return;
    }

    let frames = input.len() / input_channels;
    if frames == 0 {
        return;
    }

    output.resize(frames * output_channels, 0.0);

    if input_channels == 1 {
        for frame in 0..frames {
            let sample = input[frame];
            let out_frame = &mut output[frame * output_channels..(frame + 1) * output_channels];
            out_frame.fill(sample);
        }
        return;
    }

    if output_channels == 1 {
        for (dst, input_frame) in output.iter_mut().zip(input.chunks_exact(input_channels)) {
            let sum: f32 = input_frame.iter().copied().sum();
            *dst = sum / input_channels as f32;
        }
        return;
    }

    let copied_channels = input_channels.min(output_channels);
    for frame in 0..frames {
        let input_start = frame * input_channels;
        let output_start = frame * output_channels;
        output[output_start..output_start + copied_channels]
            .copy_from_slice(&input[input_start..input_start + copied_channels]);
    }
}

fn mix_add_to_len(destination: &mut [f32], source: &[f32], max_len: usize) {
    let len = destination.len().min(source.len()).min(max_len);
    for (dst, src) in destination[..len].iter_mut().zip(source[..len].iter()) {
        *dst += *src;
    }
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
struct RenderScratchStats {
    bus_buffer_capacities: Vec<usize>,
    active_voices_capacity: usize,
    scheduled_voices_capacity: usize,
    voice_ids_capacity: usize,
    finished_voices_capacity: usize,
    decoded_capacity: usize,
    resampled_capacity: usize,
    channel_matched_capacity: usize,
    processed_capacity: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::attenuation::AttenuationModel;
    use crate::voice::source::VoiceSource;
    use glam::Vec3;

    fn apply_test_voice(
        mixer: &mut AudioMixerState,
        voice_id: u32,
        bus: BusId,
        clip: Arc<[f32]>,
        spatial: Option<SpatialParams>,
    ) {
        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(voice_id),
            source: VoiceSource::Buffer,
            bus,
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial,
        });
    }

    fn render_test_clip(
        bus: BusId,
        bus_volume: Option<f32>,
        muted: bool,
        spatial: Option<SpatialParams>,
    ) -> Vec<f32> {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 8usize;
        let clip: Arc<[f32]> = vec![0.5f32; frames].into();
        apply_test_voice(&mut mixer, 1, bus, clip, spatial);
        if let Some(volume) = bus_volume {
            mixer.apply_command(AudioCommand::SetBusVolume {
                bus_id: bus,
                volume,
                fade_ms: 0,
            });
        }
        if muted {
            mixer.apply_command(AudioCommand::SetBusMute {
                bus_id: bus,
                muted: true,
            });
        }

        let mut output = vec![0.0f32; frames * 2];
        mixer.render(&mut output, frames, 2, 48_000);
        output
    }

    fn peak_abs(samples: &[f32]) -> f32 {
        samples
            .iter()
            .map(|sample| sample.abs())
            .fold(0.0, f32::max)
    }

    fn stereo_energy(samples: &[f32]) -> (f32, f32) {
        samples
            .chunks_exact(2)
            .fold((0.0, 0.0), |(left, right), frame| {
                (left + frame[0] * frame[0], right + frame[1] * frame[1])
            })
    }

    #[test]
    fn new_from_default_config_has_five_buses() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        assert_eq!(mixer.buses.len(), 5); // master + 4 sub-buses
    }

    #[test]
    fn master_bus_is_first() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        assert_eq!(mixer.buses[0].id, BusId(0));
        assert_eq!(mixer.buses[0].name, "Master");
        assert!(mixer.buses[0].parent.is_none());
    }

    #[test]
    fn sub_buses_have_correct_parent() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        for bus in &mixer.buses[1..] {
            assert_eq!(bus.parent, Some(BusId(0)));
        }
    }

    #[test]
    fn master_bus_children_match_sub_buses() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        assert_eq!(mixer.buses[0].children.len(), 4);
        assert_eq!(mixer.buses[0].children, mixer.sub_bus_ids);
    }

    #[test]
    fn apply_bus_mute() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let sfx_id = BusId(2); // "SFX" bus
        assert!(!mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);

        mixer.apply_command(AudioCommand::SetBusMute {
            bus_id: sfx_id,
            muted: true,
        });
        assert!(mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);

        mixer.apply_command(AudioCommand::SetBusMute {
            bus_id: sfx_id,
            muted: false,
        });
        assert!(!mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);
    }

    #[test]
    fn apply_bus_volume() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        mixer.apply_command(AudioCommand::SetBusVolume {
            bus_id: BusId(1),
            volume: 0.5,
            fade_ms: 0,
        });
        let bus = mixer.buses.iter().find(|b| b.id == BusId(1)).unwrap();
        assert!((bus.volume - 0.5).abs() < 1e-6);
    }

    #[test]
    fn apply_listener_state() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        mixer.apply_command(AudioCommand::SetListenerState {
            position: Vec3::new(1.0, 2.0, 3.0),
            forward: Vec3::NEG_Z,
            up: Vec3::Y,
            velocity: Vec3::new(0.0, 0.0, -5.0),
        });
        assert_eq!(mixer.listener.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(mixer.listener.velocity, Vec3::new(0.0, 0.0, -5.0));
    }

    #[test]
    fn apply_master_volume() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        mixer.apply_command(AudioCommand::SetMasterVolume { volume: 0.75 });
        assert!((mixer.master_volume - 0.75).abs() < 1e-6);
    }

    #[test]
    fn apply_clock_pause() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        assert!(!mixer.clock.is_paused());
        mixer.apply_command(AudioCommand::SetDspClockPause { paused: true });
        assert!(mixer.clock.is_paused());
    }

    #[test]
    fn render_zero_fills() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let mut output = vec![1.0f32; 1024];
        mixer.render(&mut output, 512, 2, 48000);
        assert!(output.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn render_play_voice_writes_non_silent_pcm() {
        let output = render_test_clip(BusId(0), None, false, None);

        assert!(
            output.iter().any(|sample| sample.abs() > 0.0),
            "a play command should render non-silent PCM"
        );
    }

    #[test]
    fn render_bus_volume_scales_pcm() {
        let full = render_test_clip(BusId(1), Some(1.0), false, None);
        let quiet = render_test_clip(BusId(1), Some(0.25), false, None);

        assert!(peak_abs(&full) > peak_abs(&quiet) * 3.5);
    }

    #[test]
    fn render_bus_mute_silences_pcm() {
        let output = render_test_clip(BusId(1), Some(1.0), true, None);

        assert!(
            output.iter().all(|sample| sample.abs() == 0.0),
            "muting the routed bus should silence the rendered output"
        );
    }

    #[test]
    fn render_spatial_position_biases_stereo_energy() {
        let output = render_test_clip(
            BusId(0),
            None,
            false,
            Some(SpatialParams {
                position: Vec3::X,
                min_distance: 0.1,
                max_distance: 100.0,
                ..Default::default()
            }),
        );
        let (left, right) = stereo_energy(&output);

        // The default listener faces +Z with up +Y, so its right axis
        // (forward x up) is -X; a +X-positioned voice is therefore to the
        // listener's left and must bias the left output.
        assert!(
            left > right,
            "a +X-positioned voice should bias left output for a +Z-facing listener"
        );
    }

    #[test]
    fn spatial_voice_pan_biases_rendered_channels() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 4usize;
        let clip: Arc<[f32]> = vec![1.0f32; frames].into();

        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(31),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 1.0,
            looping: false,
            spatial: Some(SpatialParams {
                position: Vec3::NEG_Z,
                ..Default::default()
            }),
        });

        let mut output = vec![0.0f32; frames * 2];
        mixer.render(&mut output, frames, 2, 48000);

        for frame in output.chunks_exact(2) {
            assert!(frame[0].abs() < 1e-6);
            assert!(frame[1] > 0.0);
        }
    }

    fn spatial_with_velocity(velocity: Vec3) -> SpatialParams {
        SpatialParams {
            position: Vec3::new(100.0, 0.0, 0.0),
            velocity,
            min_distance: 0.1,
            max_distance: 1000.0,
            attenuation_model: AttenuationModel::Linear,
        }
    }

    /// Render one callback against a spatial voice with the given source
    /// velocity and return how many source frames it consumed.
    fn source_frames_consumed_for_velocity(velocity: Vec3) -> usize {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 64usize;
        // Clip long enough that consumption is bounded by `frames`, not length.
        let clip: Arc<[f32]> = vec![0.5f32; frames * 8].into();
        apply_test_voice(
            &mut mixer,
            1,
            BusId(0),
            clip,
            Some(spatial_with_velocity(velocity)),
        );

        let mut output = vec![0.0f32; frames * 2];
        mixer.render(&mut output, frames, 2, 48_000);

        mixer.active_voices[&VoiceId(1)].playback_position
    }

    #[test]
    fn doppler_approaching_source_consumes_more_source_frames() {
        // Source at (100,0,0) moving toward the listener at the origin. The
        // doppler shift raises the effective pitch, so more source frames are
        // consumed in a single callback than at rest.
        let at_rest = source_frames_consumed_for_velocity(Vec3::ZERO);
        let approaching = source_frames_consumed_for_velocity(Vec3::new(-100.0, 0.0, 0.0));

        assert!(
            approaching > at_rest,
            "approaching source should consume more source frames (approaching={approaching}, at_rest={at_rest})"
        );
    }

    #[test]
    fn doppler_receding_source_consumes_fewer_source_frames() {
        let at_rest = source_frames_consumed_for_velocity(Vec3::ZERO);
        let receding = source_frames_consumed_for_velocity(Vec3::new(100.0, 0.0, 0.0));

        assert!(
            receding < at_rest,
            "receding source should consume fewer source frames (receding={receding}, at_rest={at_rest})"
        );
    }

    #[test]
    fn apply_speed_of_sound_updates_field() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        assert!((mixer.speed_of_sound - config.speed_of_sound).abs() < 1e-6);
        mixer.apply_command(AudioCommand::SetSpeedOfSound { speed: 200.0 });
        assert!((mixer.speed_of_sound - 200.0).abs() < 1e-6);
    }

    #[test]
    fn play_scheduled_queues_and_dispatches() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);

        let clip: Arc<[f32]> = vec![0.5f32; 960].into();

        // Schedule a voice to play at sample 1000
        mixer.apply_command(AudioCommand::PlayScheduled {
            voice_id: VoiceId(42),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            dsp_sample: 1000,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        assert_eq!(mixer.scheduled_voices.len(), 1);
        assert!(mixer.active_voices.is_empty());

        // Advance clock to 999 -- not yet due
        mixer.advance_clock(999);
        mixer.dispatch_scheduled();
        assert_eq!(mixer.scheduled_voices.len(), 1);
        assert!(mixer.active_voices.is_empty());

        // Advance clock to 1000 -- now due
        mixer.advance_clock(1);
        mixer.dispatch_scheduled();
        assert!(mixer.scheduled_voices.is_empty());
        assert!(mixer.active_voices.contains_key(&VoiceId(42)));
    }

    #[test]
    fn play_scheduled_sorted_by_dsp_sample() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);

        let clip: Arc<[f32]> = vec![0.5f32; 960].into();

        // Schedule out of order
        for (id, sample) in [(1u32, 3000u64), (2, 1000), (3, 2000)] {
            mixer.apply_command(AudioCommand::PlayScheduled {
                voice_id: VoiceId(id),
                source: VoiceSource::Buffer,
                bus: BusId(0),
                priority: 128,
                dsp_sample: sample,
                clip_data: clip.clone(),
                clip_sample_rate: 48000,
                clip_channels: 1,
                start_frame: 0,
                fade_in_samples: 0,
                volume: 1.0,
                pitch: 1.0,
                pan: 0.0,
                looping: false,
                spatial: None,
            });
        }

        // Should be sorted ascending
        assert_eq!(mixer.scheduled_voices[0].dsp_sample, 1000);
        assert_eq!(mixer.scheduled_voices[1].dsp_sample, 2000);
        assert_eq!(mixer.scheduled_voices[2].dsp_sample, 3000);

        // Advance past 2000 -- two should dispatch
        mixer.advance_clock(2000);
        mixer.dispatch_scheduled();
        assert_eq!(mixer.scheduled_voices.len(), 1);
        assert_eq!(mixer.active_voices.len(), 2);
        assert!(mixer.active_voices.contains_key(&VoiceId(2)));
        assert!(mixer.active_voices.contains_key(&VoiceId(3)));
    }

    #[test]
    fn play_scheduled_dispatches_during_render() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);

        let clip: Arc<[f32]> = vec![1.0f32; 960].into();

        // Advance clock past scheduled time before render
        mixer.advance_clock(500);

        mixer.apply_command(AudioCommand::PlayScheduled {
            voice_id: VoiceId(99),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            dsp_sample: 100, // already in the past
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        // render should dispatch scheduled voices
        let mut output = vec![0.0f32; 1024];
        mixer.render(&mut output, 512, 2, 48000);

        assert!(mixer.scheduled_voices.is_empty());
        assert!(mixer.active_voices.contains_key(&VoiceId(99)));
    }

    #[test]
    fn render_dispatches_all_due_scheduled_voices() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let clip: Arc<[f32]> = vec![1.0f32; 16].into();

        mixer.advance_clock(100);
        for id in 0..300u32 {
            mixer.apply_command(AudioCommand::PlayScheduled {
                voice_id: VoiceId(id),
                source: VoiceSource::Buffer,
                bus: BusId(0),
                priority: 128,
                dsp_sample: 100,
                clip_data: clip.clone(),
                clip_sample_rate: 48000,
                clip_channels: 1,
                start_frame: 0,
                fade_in_samples: 0,
                volume: 1.0,
                pitch: 1.0,
                pan: 0.0,
                looping: false,
                spatial: None,
            });
        }

        let mut output = vec![0.0f32; 64];
        mixer.render(&mut output, 32, 2, 48000);

        assert!(mixer.scheduled_voices.is_empty());
        assert_eq!(mixer.active_voices.len(), 300);
    }

    #[test]
    fn render_resizes_bus_buffers_to_callback_sample_count() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig {
            buffer_size: 8,
            ..Default::default()
        };
        let mut mixer = AudioMixerState::new_from_config(&config);

        let frames = 32usize;
        let channels = 2usize;
        let clip: Arc<[f32]> = vec![1.0f32; frames].into();
        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(7),
            source: VoiceSource::Buffer,
            bus: BusId(1),
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.render(&mut output, frames, channels, 48000);

        assert!(mixer
            .buses
            .iter()
            .all(|bus| bus.mix_buffer.len() == frames * channels));
        assert!(
            output[config.buffer_size as usize * channels..]
                .iter()
                .any(|&sample| sample != 0.0),
            "samples beyond the configured startup buffer must be rendered"
        );
    }

    #[test]
    fn render_matches_non_stereo_callback_sample_count() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig {
            buffer_size: 4,
            ..Default::default()
        };
        let mut mixer = AudioMixerState::new_from_config(&config);

        let frames = 16usize;
        let channels = 6usize;
        let clip: Arc<[f32]> = vec![0.5f32; frames].into();
        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(17),
            source: VoiceSource::Buffer,
            bus: BusId(1),
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.render(&mut output, frames, channels, 48000);

        assert!(mixer
            .buses
            .iter()
            .all(|bus| bus.mix_buffer.len() == frames * channels));
        assert!(
            output.iter().all(|&sample| sample != 0.0),
            "mono input should be expanded to the full callback channel count"
        );
    }

    #[test]
    fn non_stereo_fade_advances_once_per_frame() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 4usize;
        let channels = 6usize;
        let clip: Arc<[f32]> = vec![1.0f32; frames].into();

        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(23),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });
        mixer.apply_command(AudioCommand::StopVoice {
            voice_id: VoiceId(23),
            fade_ms: 1,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.render(&mut output, frames, channels, 48000);

        for frame in output.chunks_exact(channels) {
            let first = frame[0];
            assert!(
                frame.iter().all(|sample| (*sample - first).abs() < 1e-6),
                "all channels in one frame should share the same fade gain"
            );
        }
    }

    #[test]
    fn warmed_render_reuses_scratch_capacity() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 512usize;
        let channels = 6usize;
        let output_rate = 48000u32;
        let active_clip: Arc<[f32]> = vec![0.25f32; 8192].into();
        let scheduled_clip: Arc<[f32]> = vec![0.5f32; 8192].into();

        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(8),
            source: VoiceSource::Buffer,
            bus: BusId(1),
            priority: 128,
            clip_data: active_clip,
            clip_sample_rate: 96000,
            clip_channels: 2,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: true,
            spatial: None,
        });

        mixer.advance_clock(128);
        mixer.apply_command(AudioCommand::PlayScheduled {
            voice_id: VoiceId(9),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            dsp_sample: 64,
            clip_data: scheduled_clip,
            clip_sample_rate: 22050,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 0.5,
            pan: 0.0,
            looping: true,
            spatial: None,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.prepare_render(frames, channels, output_rate, 8);
        let before = mixer.render_scratch_stats();

        // This proves the warmed shape is allocation-stable at the container
        // capacity level. It does not make the remaining HashMap mixer design
        // hard-realtime safe when new, larger voice shapes arrive after warmup.
        mixer.render(&mut output, frames, channels, output_rate);
        let after = mixer.render_scratch_stats();

        assert_eq!(
            before, after,
            "prepared render should not grow scratch, bus, or voice container capacities"
        );
        assert!(mixer.active_voices.contains_key(&VoiceId(9)));
        assert!(output.iter().any(|&sample| sample != 0.0));
    }
}
