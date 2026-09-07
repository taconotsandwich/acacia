use super::*;
use crate::mixer::reclaim::Reclaim;
use crate::spatial::doppler::doppler_pitch;
use crate::spatial::panning::constant_power_pan;
use crate::spatial::voice::SpatialVoiceState;
mod gains;
use crate::voice::stream::StreamingReadStatus;
use gains::apply_voice_gains;

use crate::resample;
use resample::{convert_source_format_into, streaming_input_frames, ResampleSpec};

enum VoiceRenderResult {
    Rendered {
        bus: BusId,
        finished: Option<usize>,
        underrun_frames: u64,
    },
    Finished,
    Skipped,
}

#[derive(Clone, Copy)]
struct RenderCallbackShape {
    frames: usize,
    channels: usize,
    sample_rate: u32,
    sample_count: usize,
    max_pitch: f32,
}

impl MixerEngine {
    /// Render the requested callback without changing fixed buffer capacities.
    /// Oversized callbacks are processed as consecutive `max_frames` chunks.
    pub fn render(&mut self, output: &mut [f32], frames: usize, channels: usize, sample_rate: u32) {
        self.reclaimer.retry_pending();
        output.fill(0.0);
        if frames == 0
            || channels == 0
            || channels > self.render_limits.out_channels
            || sample_rate == 0
            || sample_rate != self.output_sample_rate
        {
            return;
        }

        let render_frames = frames.min(output.len() / channels);
        let max_chunk_frames = self.render_limits.max_frames;
        let mut frame_offset = 0;
        while frame_offset < render_frames {
            let dispatch_sample = self.clock.current_samples() + frame_offset as u64;
            let mut chunk_frames = (render_frames - frame_offset).min(max_chunk_frames);
            if let Some(next_sample) = self.scheduled_voices.next_dsp_sample() {
                let frames_until_start = next_sample.saturating_sub(dispatch_sample);
                if frames_until_start != 0 {
                    chunk_frames =
                        chunk_frames.min(usize::try_from(frames_until_start).unwrap_or(usize::MAX));
                }
            }
            let sample_start = frame_offset * channels;
            let sample_end = sample_start + chunk_frames * channels;
            self.render_chunk(
                &mut output[sample_start..sample_end],
                chunk_frames,
                channels,
                sample_rate,
                dispatch_sample,
            );
            frame_offset += chunk_frames;
        }
        self.reclaimer.retry_pending();
    }

    fn render_chunk(
        &mut self,
        output: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        dispatch_sample: u64,
    ) {
        self.dispatch_scheduled_at(dispatch_sample);
        let sample_count = frames * channels;
        for bus in &mut self.graph.buses {
            bus.mix_buffer[..sample_count].fill(0.0);
        }

        let listener = self.listener.clone();
        let speed_of_sound = self.speed_of_sound;
        let master_id = self.master_id;
        let max_pitch = self.render_limits.max_pitch;
        let paused: [bool; 64] = std::array::from_fn(|i| {
            self.graph
                .buses
                .get(i)
                .is_some_and(|bus| self.graph.paused(bus.id))
        });
        let buses = &mut self.graph.buses;
        let active_voices = &mut self.active_voices;
        let scratch = &mut self.render_scratch;
        let diagnostics = &self.diagnostics;
        let reclaimer = &mut self.reclaimer;
        let shape = RenderCallbackShape {
            frames,
            channels,
            sample_rate,
            sample_count,
            max_pitch,
        };

        let mut finished_voices = 0;
        for (slot, spatial_state) in active_voices
            .slots_mut()
            .iter_mut()
            .zip(self.spatial_voices.iter_mut())
        {
            let result = {
                let Some(voice) = slot.as_mut() else {
                    continue;
                };
                let bus_index = buses
                    .iter()
                    .position(|bus| bus.id == voice.bus)
                    .unwrap_or(0);
                if paused[bus_index] {
                    voice.report(crate::PlaybackState::Paused, dispatch_sample);
                    continue;
                }
                let state = match voice.state {
                    VoiceState::Paused => crate::PlaybackState::Paused,
                    VoiceState::Stopping => crate::PlaybackState::Stopping,
                    _ => crate::PlaybackState::Playing,
                };
                voice.report(state, dispatch_sample);
                spatial_state.bind(voice.id);
                render_voice_to_scratch(
                    voice,
                    shape,
                    &listener,
                    speed_of_sound,
                    scratch,
                    spatial_state,
                )
            };

            let (bus, finished, underrun_frames) = match result {
                VoiceRenderResult::Rendered {
                    bus,
                    finished,
                    underrun_frames,
                } => (Some(bus), finished, underrun_frames),
                VoiceRenderResult::Finished => (None, Some(0), 0),
                VoiceRenderResult::Skipped => (None, None, 0),
            };
            diagnostics.record_stream_underrun(underrun_frames);

            if let Some(bus_id) = bus {
                let bus_index = buses
                    .iter()
                    .position(|bus| bus.id == bus_id)
                    .or_else(|| buses.iter().position(|bus| bus.id == master_id));
                if let Some(index) = bus_index {
                    mix_add_to_len(
                        &mut buses[index].mix_buffer,
                        &scratch.processed,
                        sample_count,
                    );
                }
            }

            if let Some(frame) = finished {
                let voice = slot.take().expect("rendered slot still contains its voice");
                voice.report(
                    if voice.state == VoiceState::Stopping {
                        crate::PlaybackState::Stopped
                    } else {
                        crate::PlaybackState::Finished
                    },
                    dispatch_sample.saturating_add(frame as u64),
                );
                reclaimer.defer(Reclaim::Voice(voice));
                finished_voices += 1;
            }
        }
        active_voices.record_removed_slots(finished_voices);

        self.graph
            .process(frames, channels, sample_rate, dispatch_sample);

        let master_index = self
            .graph
            .buses
            .iter()
            .position(|bus| bus.id == self.master_id)
            .unwrap_or(0);
        let master = &self.graph.buses[master_index].mix_buffer[..sample_count];
        for (out_sample, mixed) in output.iter_mut().zip(master) {
            let value = *mixed * self.master_volume;
            *out_sample = if value.is_finite() { value } else { 0.0 };
        }
    }
}

fn render_voice_to_scratch(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
    spatial_state: &mut SpatialVoiceState,
) -> VoiceRenderResult {
    if voice.state == VoiceState::Paused || voice.state == VoiceState::Inactive {
        return VoiceRenderResult::Skipped;
    }

    if voice.spatial.is_none() {
        spatial_state.tail_remaining = 0;
    }
    let stop_frame =
        (voice.state == VoiceState::Stopping).then_some(voice.fade.remaining_samples() as usize);
    if spatial_state.tail_remaining > 0 {
        let end_frame = spatial_state
            .tail_remaining
            .min(stop_frame.unwrap_or(usize::MAX));
        scratch.clear();
        scratch.processed.resize(shape.sample_count, 0.0);
        apply_voice_gains(voice, shape, listener, scratch, spatial_state);
        spatial_state.tail_remaining = spatial_state.tail_remaining.saturating_sub(shape.frames);
        return VoiceRenderResult::Rendered {
            bus: voice.bus,
            finished: (end_frame <= shape.frames).then_some(end_frame),
            underrun_frames: 0,
        };
    }
    let clip_channels = usize::from(voice.clip_channels);
    if clip_channels == 0 {
        return VoiceRenderResult::Finished;
    }
    if matches!(
        &voice.sample_source,
        VoiceSampleSource::Buffer(clip_data) if clip_data.len() / clip_channels == 0
    ) {
        return VoiceRenderResult::Finished;
    }

    let doppler = match &voice.spatial {
        Some(spatial) => doppler_pitch(
            spatial.position,
            spatial.velocity,
            listener.position,
            listener.velocity,
            speed_of_sound,
        ),
        None => 1.0,
    };
    let pitch = (voice.pitch * doppler).clamp(1.0 / 16.0, shape.max_pitch);
    let effective_src_rate = effective_source_rate(voice.clip_sample_rate, pitch);
    scratch.clear();

    let (source_finished, underrun_frames) = match &mut voice.sample_source {
        VoiceSampleSource::Buffer(clip_data) => {
            let total_frames = clip_data.len() / clip_channels;
            let mut start_frame = voice.playback_position / clip_channels;
            if voice.looping {
                start_frame %= total_frames;
            } else if start_frame >= total_frames {
                return VoiceRenderResult::Finished;
            }
            let input_frames = streaming_input_frames(
                shape.frames,
                voice.resample_phase,
                effective_src_rate,
                shape.sample_rate,
            );
            copy_buffer_frames(
                clip_data,
                clip_channels,
                start_frame,
                input_frames,
                voice.looping,
                &mut scratch.decoded,
            );
            if scratch.decoded.is_empty() {
                return VoiceRenderResult::Finished;
            }
            convert_source_format_into(
                &scratch.decoded,
                ResampleSpec {
                    input_channels: clip_channels,
                    source_rate: effective_src_rate,
                    output_rate: shape.sample_rate,
                    source_phase: voice.resample_phase,
                    output_channels: shape.channels,
                    max_output_frames: shape.frames,
                },
                &mut scratch.channel_matched,
            );
            let decoded_frames = scratch.decoded.len() / clip_channels;
            let rendered_frames = scratch.channel_matched.len() / shape.channels;
            let next_source_position = voice.resample_phase
                + rendered_frames as f64 * effective_src_rate as f64 / shape.sample_rate as f64;
            let consumed_frames = (next_source_position.floor() as usize).min(decoded_frames);
            voice.resample_phase = next_source_position - consumed_frames as f64;
            let next_frame = start_frame.saturating_add(consumed_frames);
            voice.playback_position = if voice.looping {
                next_frame % total_frames * clip_channels
            } else {
                next_frame.min(total_frames) * clip_channels
            };
            (!voice.looping && next_frame >= total_frames, 0)
        }
        VoiceSampleSource::Stream(stream) => {
            let underruns_before = stream.underrun_frames();
            match stream.synchronize_resample_generation() {
                Some(true) => voice.resample_phase = 0.0,
                Some(false) => {}
                None => {
                    voice.resample_phase = 0.0;
                    return VoiceRenderResult::Skipped;
                }
            }
            let input_frames = streaming_input_frames(
                shape.frames,
                voice.resample_phase,
                effective_src_rate,
                shape.sample_rate,
            );
            let read = stream.pull_resample_input(input_frames);
            if read.status == StreamingReadStatus::Flushed || read.generation_changed {
                voice.resample_phase = 0.0;
                return VoiceRenderResult::Skipped;
            }
            let decoded = stream.resample_input();
            if decoded.is_empty() {
                if read.status == StreamingReadStatus::Ended {
                    return VoiceRenderResult::Finished;
                }
                stream.record_resample_underrun(
                    shape.frames,
                    effective_src_rate,
                    shape.sample_rate,
                );
                scratch.processed.resize(shape.sample_count, 0.0);
                let underrun_frames = stream.underrun_frames() - underruns_before;
                apply_voice_gains(voice, shape, listener, scratch, spatial_state);
                return VoiceRenderResult::Rendered {
                    bus: voice.bus,
                    finished: stop_frame.filter(|frame| *frame <= shape.frames),
                    underrun_frames,
                };
            }
            let decoded_frames = decoded.len() / clip_channels;
            convert_source_format_into(
                decoded,
                ResampleSpec {
                    input_channels: clip_channels,
                    source_rate: effective_src_rate,
                    output_rate: shape.sample_rate,
                    source_phase: voice.resample_phase,
                    output_channels: shape.channels,
                    max_output_frames: shape.frames,
                },
                &mut scratch.channel_matched,
            );
            let rendered_frames = scratch.channel_matched.len() / shape.channels;
            stream.record_resample_underrun(
                shape.frames.saturating_sub(rendered_frames),
                effective_src_rate,
                shape.sample_rate,
            );
            let next_source_position = voice.resample_phase
                + rendered_frames as f64 * effective_src_rate as f64 / shape.sample_rate as f64;
            let consumed_frames = (next_source_position.floor() as usize).min(decoded_frames);
            voice.resample_phase = next_source_position - consumed_frames as f64;
            stream.discard_resample_input(consumed_frames);
            (
                stream.resample_input_drained(),
                stream.underrun_frames() - underruns_before,
            )
        }
    };

    scratch.processed.resize(shape.sample_count, 0.0);
    apply_voice_gains(voice, shape, listener, scratch, spatial_state);
    if source_finished && voice.spatial.is_some() && shape.channels == 2 {
        let silent_frames = shape
            .frames
            .saturating_sub(scratch.channel_matched.len() / shape.channels);
        spatial_state.tail_remaining = spatial_state
            .renderer
            .tail_frames()
            .saturating_sub(silent_frames);
    }
    let source_end = if source_finished && spatial_state.tail_remaining == 0 {
        let tail = if voice.spatial.is_some() && shape.channels == 2 {
            spatial_state.renderer.tail_frames()
        } else {
            0
        };
        Some((scratch.channel_matched.len() / shape.channels + tail).min(shape.frames))
    } else {
        None
    };
    let fade_end = stop_frame.filter(|frame| *frame <= shape.frames);
    let finished = match (source_end, fade_end) {
        (Some(source), Some(fade)) => Some(source.min(fade)),
        (source, fade) => source.or(fade),
    };
    VoiceRenderResult::Rendered {
        bus: voice.bus,
        finished,
        underrun_frames,
    }
}

fn copy_buffer_frames(
    clip_data: &[f32],
    channels: usize,
    start_frame: usize,
    requested_frames: usize,
    looping: bool,
    output: &mut Vec<f32>,
) {
    let total_frames = clip_data.len() / channels;
    let mut frame = start_frame;
    let mut copied = 0;
    while copied < requested_frames {
        let available = total_frames.saturating_sub(frame);
        if available == 0 {
            if looping {
                frame = 0;
                continue;
            }
            break;
        }
        let count = available.min(requested_frames - copied);
        let sample_start = frame * channels;
        let sample_end = sample_start + count * channels;
        output.extend_from_slice(&clip_data[sample_start..sample_end]);
        frame += count;
        copied += count;
    }
}

fn effective_source_rate(clip_sample_rate: u32, pitch: f32) -> u32 {
    (f64::from(clip_sample_rate) * f64::from(pitch)).max(1.0) as u32
}

fn mix_add_to_len(destination: &mut [f32], source: &[f32], max_len: usize) {
    let len = destination.len().min(source.len()).min(max_len);
    for (destination, source) in destination[..len].iter_mut().zip(&source[..len]) {
        *destination += *source;
    }
}
