use super::*;
use crate::mixer::cost::Stopwatch;
use crate::mixer::reclaim::Reclaim;
use crate::spatial::doppler::doppler_pitch;
use crate::spatial::panning::constant_power_pan;
use crate::spatial::voice::SpatialVoiceState;
mod gains;
mod routing;
mod stream;
use crate::voice::stream::StreamingReadStatus;
use gains::apply_voice_gains;

use crate::resample;
use resample::{ResampleSpec, convert_source_format_into, streaming_input_frames};

enum VoiceRenderResult {
    Rendered {
        bus: BusId,
        finished: Option<usize>,
        underrun_frames: u64,
    },
    Skipped,
}

#[derive(Clone, Copy)]
struct RenderCallbackShape {
    frames: usize,
    channels: usize,
    sample_rate: u32,
    sample_count: usize,
    max_pitch: f32,
    dsp_sample: u64,
    compensation_tail: usize,
}

impl MixerEngine {
    /// Render the requested callback without changing fixed buffer capacities.
    /// Oversized callbacks are processed as consecutive `max_frames` chunks.
    /// A rendered block records its wall time in the diagnostics.
    pub fn render(&mut self, output: &mut [f32], frames: usize, channels: usize, sample_rate: u32) {
        let stopwatch = Stopwatch::start();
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
            let boundaries = [
                self.scheduled_voices.next_dsp_sample(),
                self.next_transport_sample(),
                self.next_stop_sample(),
            ];
            for next_sample in boundaries.into_iter().flatten() {
                let frames_until = next_sample.saturating_sub(dispatch_sample);
                if frames_until != 0 {
                    chunk_frames =
                        chunk_frames.min(usize::try_from(frames_until).unwrap_or(usize::MAX));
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
        self.diagnostics
            .record_render_cost(stopwatch.elapsed(), render_frames, sample_rate);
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
        self.apply_transport_at(dispatch_sample);
        self.apply_stops_at(dispatch_sample);
        self.graph.solo =
            crate::mixer::solo::SoloRouting::prepare(&self.graph, &self.active_voices);
        let solo = self.graph.solo;
        self.graph.profile.begin(&self.graph.layout);
        let sample_count = frames * channels;
        for bus in &mut self.graph.buses {
            bus.mix_buffer[..sample_count].fill(0.0);
        }

        if let Some(compensation) = &mut self.compensation {
            compensation.prepare(&self.graph, &self.active_voices, channels, sample_rate);
        }
        let listener = self.listener.clone();
        let speed_of_sound = self.speed_of_sound;
        let max_pitch = self.render_limits.max_pitch;
        let paused: [bool; 64] = std::array::from_fn(|i| {
            self.graph
                .buses
                .get(i)
                .is_some_and(|bus| self.graph.paused(bus.id))
        });
        let buses = &mut self.graph.buses;
        let profile = &mut self.graph.profile;
        let layout = &self.graph.layout;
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
            dsp_sample: dispatch_sample,
            compensation_tail: 0,
        };

        let mut finished_voices = 0;
        for (voice_slot, (slot, spatial_state)) in active_voices
            .slots_mut()
            .iter_mut()
            .zip(self.spatial_voices.iter_mut())
            .enumerate()
        {
            let Some(voice) = slot.as_mut() else {
                continue;
            };
            let voice_stopwatch = Stopwatch::start();
            let result = {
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
                let compensation_tail = self
                    .compensation
                    .as_ref()
                    .map_or(0, |c| c.voice_tail(voice, &self.graph.layout));
                if let Some(remaining) = &mut voice.tail_remaining {
                    *remaining = remaining
                        .saturating_add(compensation_tail)
                        .saturating_sub(voice.compensation_tail);
                }
                voice.compensation_tail = compensation_tail;
                render_voice_to_scratch(
                    voice,
                    RenderCallbackShape {
                        compensation_tail,
                        ..shape
                    },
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
                VoiceRenderResult::Skipped => (None, None, 0),
            };
            diagnostics.record_stream_underrun(underrun_frames);

            if bus.is_some() {
                let rendered_samples = finished.map_or(sample_count, |frames| frames * channels);
                for tap in slot
                    .as_mut()
                    .expect("rendered voice")
                    .pcm
                    .iter_mut()
                    .flatten()
                {
                    tap.analyze(
                        &scratch.processed[..rendered_samples],
                        channels,
                        sample_rate,
                        dispatch_sample,
                    );
                }
                routing::mix_voice_routes(
                    buses,
                    solo,
                    scratch,
                    slot.as_ref().expect("rendered voice"),
                    voice_slot,
                    rendered_samples,
                    self.compensation.as_deref_mut(),
                );
                profile.voice(
                    slot.as_ref().expect("rendered voice"),
                    layout,
                    voice_stopwatch.elapsed(),
                );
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

        self.graph.process(
            frames,
            channels,
            sample_rate,
            dispatch_sample,
            self.compensation.as_deref_mut(),
        );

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

    let stop_frame =
        (voice.state == VoiceState::Stopping).then_some(voice.fade.remaining_samples() as usize);
    if voice.tail_remaining.is_some() {
        scratch.clear();
        return process_voice(voice, shape, listener, scratch, spatial_state, true, 0);
    }
    let clip_channels = usize::from(voice.clip_channels);
    if clip_channels == 0 {
        scratch.clear();
        return process_voice(voice, shape, listener, scratch, spatial_state, true, 0);
    }
    if matches!(
        &voice.sample_source,
        VoiceSampleSource::Buffer(clip_data) if clip_data.len() / clip_channels == 0
    ) {
        scratch.clear();
        return process_voice(voice, shape, listener, scratch, spatial_state, true, 0);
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
    let mut effective_src_rate = effective_source_rate(voice.clip_sample_rate, pitch);
    let frame_channels = u64::from(voice.clip_channels);
    let progress_start = (voice.playback_position / frame_channels) as f64 + voice.resample_phase;
    let progress_loop = voice.loop_region.clone().or_else(|| {
        if let VoiceSampleSource::Buffer(data) = &voice.sample_source {
            voice
                .looping
                .then_some(0..(data.len() / clip_channels) as u64)
        } else {
            None
        }
    });
    let source_frames = shape.frames.min(stop_frame.unwrap_or(usize::MAX));
    scratch.clear();

    let (source_finished, underrun_frames) = match &mut voice.sample_source {
        VoiceSampleSource::Oscillator(oscillator) => {
            // Oscillators run directly at the output rate; pitch changes their
            // frequency without changing elapsed playback time or resampling.
            effective_src_rate = f64::from(shape.sample_rate);
            for _ in 0..source_frames {
                let value = oscillator.sample(shape.sample_rate, pitch);
                scratch
                    .channel_matched
                    .extend(std::iter::repeat_n(value, shape.channels));
            }
            voice.playback_position = voice.playback_position.saturating_add(source_frames as u64);
            (false, 0)
        }
        VoiceSampleSource::Buffer(clip_data) => {
            let total_frames = (clip_data.len() / clip_channels) as u64;
            let mut start_frame = voice.playback_position / frame_channels;
            let loop_start = voice.loop_region.as_ref().map_or(0, |region| region.start);
            let loop_end = voice
                .loop_region
                .as_ref()
                .map_or(total_frames, |region| region.end);
            if voice.looping {
                if start_frame >= loop_end {
                    start_frame = loop_start + (start_frame - loop_start) % (loop_end - loop_start);
                }
            } else if start_frame >= total_frames {
                scratch.clear();
                return process_voice(voice, shape, listener, scratch, spatial_state, true, 0);
            }
            let input_frames = streaming_input_frames(
                source_frames,
                voice.resample_phase,
                effective_src_rate,
                shape.sample_rate,
            );
            copy_buffer_frames(
                clip_data,
                clip_channels,
                start_frame,
                input_frames,
                voice.looping.then_some(loop_start..loop_end),
                &mut scratch.decoded,
            );
            if scratch.decoded.is_empty() {
                scratch.clear();
                return process_voice(voice, shape, listener, scratch, spatial_state, true, 0);
            }
            convert_source_format_into(
                &scratch.decoded,
                ResampleSpec {
                    history: voice.resample_history.samples(),
                    input_channels: clip_channels,
                    source_rate: effective_src_rate,
                    output_rate: shape.sample_rate,
                    source_phase: voice.resample_phase,
                    output_channels: shape.channels,
                    max_output_frames: source_frames,
                },
                &mut scratch.channel_matched,
                &mut scratch.resample,
            );
            let decoded_frames = scratch.decoded.len() / clip_channels;
            let rendered_frames = scratch.channel_matched.len() / shape.channels;
            let next_source_position = resample::snap_source_frame(
                voice.resample_phase
                    + rendered_frames as f64 * effective_src_rate / shape.sample_rate as f64,
            );
            let consumed_frames = (next_source_position.floor() as usize).min(decoded_frames);
            voice
                .resample_history
                .advance(&scratch.decoded, consumed_frames, clip_channels);
            voice.resample_phase = next_source_position - consumed_frames as f64;
            let next_frame = start_frame.saturating_add(consumed_frames as u64);
            voice.playback_position = if voice.looping {
                if next_frame >= loop_end {
                    (loop_start + (next_frame - loop_start) % (loop_end - loop_start))
                        * frame_channels
                } else {
                    next_frame * frame_channels
                }
            } else {
                next_frame.min(total_frames) * frame_channels
            };
            (!voice.looping && next_frame >= total_frames, 0)
        }
        VoiceSampleSource::Stream(_) => {
            match stream::render_stream(
                voice,
                RenderCallbackShape {
                    frames: source_frames,
                    ..shape
                },
                effective_src_rate,
                scratch,
            ) {
                stream::StreamRenderResult::Finished => {
                    scratch.clear();
                    return process_voice(voice, shape, listener, scratch, spatial_state, true, 0);
                }
                stream::StreamRenderResult::Skipped => return VoiceRenderResult::Skipped,
                stream::StreamRenderResult::Rendered {
                    finished,
                    underrun_frames,
                    source_rate,
                } => {
                    effective_src_rate = source_rate;
                    (finished, underrun_frames)
                }
            }
        }
    };

    if source_finished {
        voice.resample_phase = 0.0;
    }
    if let Some(monitor) = &voice.monitor {
        let rate = f64::from(voice.clip_sample_rate);
        monitor.record_progress(
            crate::voice::monitor::RenderProgress {
                start: progress_start / rate,
                end: ((voice.playback_position / frame_channels) as f64 + voice.resample_phase)
                    / rate,
                step: effective_src_rate / f64::from(shape.sample_rate) / rate,
                frames: scratch.channel_matched.len() / shape.channels,
                dsp_sample: shape.dsp_sample,
                loop_region: progress_loop
                    .map(|region| region.start as f64 / rate..region.end as f64 / rate),
                looping: voice.looping,
            },
            voice.marker_writer.as_mut(),
        );
    }
    process_voice(
        voice,
        shape,
        listener,
        scratch,
        spatial_state,
        source_finished,
        underrun_frames,
    )
}

fn process_voice(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    scratch: &mut RenderScratch,
    spatial_state: &mut SpatialVoiceState,
    source_finished: bool,
    underrun_frames: u64,
) -> VoiceRenderResult {
    let source_end = source_finished
        .then(|| {
            let remaining = voice.tail_remaining.unwrap_or_else(|| {
                let spatial_tail = if voice.spatial.is_some() && shape.channels == 2 {
                    voice
                        .spatializer
                        .as_ref()
                        .unwrap_or(&spatial_state.renderer)
                        .tail_frames()
                } else {
                    0
                };
                (scratch.channel_matched.len() / shape.channels)
                    .saturating_add(voice.effects.tail_frames())
                    .saturating_add(spatial_tail)
                    .saturating_add(shape.compensation_tail)
            });
            voice.tail_remaining = Some(remaining.saturating_sub(shape.frames));
            remaining
        })
        .filter(|end| *end <= shape.frames);
    scratch.channel_matched.resize(shape.sample_count, 0.0);
    voice.effects.process(
        &mut scratch.channel_matched,
        shape.frames,
        shape.channels,
        shape.sample_rate,
        voice
            .monitor
            .as_ref()
            .map(crate::VoiceMonitor::effect_meters),
    );
    scratch.processed.resize(shape.sample_count, 0.0);
    let fade_end = (voice.state == VoiceState::Stopping)
        .then_some(voice.fade.remaining_samples() as usize)
        .filter(|frame| *frame <= shape.frames);
    apply_voice_gains(voice, shape, listener, scratch, spatial_state);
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
    start_frame: u64,
    requested_frames: usize,
    loop_region: Option<std::ops::Range<u64>>,
    output: &mut Vec<f32>,
) {
    let total_frames = (clip_data.len() / channels) as u64;
    let mut frame = start_frame;
    let mut copied = 0;
    while copied < requested_frames {
        let available = loop_region
            .as_ref()
            .map_or(total_frames, |region| region.end)
            .saturating_sub(frame);
        if available == 0 {
            if let Some(region) = &loop_region {
                frame = region.start;
                continue;
            }
            break;
        }
        // The cap is a `usize`, so the capped count fits one.
        let count = available.min((requested_frames - copied) as u64) as usize;
        // `frame` is below the loop end or the clip length, both inside the
        // in-memory clip, so it fits a `usize`.
        let sample_start = frame as usize * channels;
        let sample_end = sample_start + count * channels;
        output.extend_from_slice(&clip_data[sample_start..sample_end]);
        frame += count as u64;
        copied += count;
    }
}

fn effective_source_rate(clip_sample_rate: u32, pitch: f32) -> f64 {
    (f64::from(clip_sample_rate) * f64::from(pitch)).clamp(1.0, f64::from(u32::MAX))
}
