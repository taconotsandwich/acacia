use super::*;
use crate::mixer::cost::Stopwatch;
use crate::mixer::reclaim::Reclaim;
use crate::spatial::doppler::doppler_pitch;
use crate::spatial::panning::constant_power_pan;
use crate::spatial::voice::SpatialVoiceState;
mod gains;
pub(crate) mod graph_clip;
mod playback_rate;
mod routing;
mod source;
mod stream;
mod time_stretch;
mod transposition;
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

fn source_frame_limit(voice: &ActiveVoice, frames: usize) -> usize {
    let stop =
        (voice.state == VoiceState::Stopping).then_some(voice.fade.remaining_samples() as usize);
    let transition = voice
        .transition_out
        .then_some(voice.seek_ramp.remaining_samples() as usize);
    stop.into_iter().chain(transition).fold(frames, usize::min)
}

struct VoiceRenderContext<'a> {
    listener: &'a ListenerSet,
    buses: &'a [crate::mixer::bus::Bus],
    compensation: Option<crate::mixer::compensation::ChainCompensation<'a>>,
}

#[derive(Clone, Copy)]
struct RenderCallbackShape {
    render_samples: bool,
    frames: usize,
    channels: usize,
    stereo_pair: Option<[usize; 2]>,
    sample_rate: u32,
    sample_count: usize,
    max_playback_rate: f32,
    dsp_sample: u64,
    compensation_tail: usize,
    control_frame: usize,
}

impl MixerEngine {
    /// Render the requested callback without changing fixed buffer capacities.
    /// Oversized callbacks are processed as consecutive `max_frames` chunks.
    /// A rendered block records its wall time in the diagnostics.
    pub fn render(&mut self, output: &mut [f32], frames: usize, channels: usize, sample_rate: u32) {
        let cost_window = self.diagnostics.render_window();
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
        if self.command_position.stopped()
            && self.reclaimer.prepare_objects(1)
            && let Some(timeline) = self.command_position.retire()
        {
            self.reclaimer
                .defer(crate::mixer::reclaim::Reclaim::CommandTimeline(timeline));
        }
        let paused = self.clock.is_paused();
        let render_frame = self.command_position.frame();
        let ticket = self.command_position.begin_render(
            render_frames,
            channels,
            sample_rate,
            self.clock.current_samples(),
            paused,
            self.render_limits.max_frames,
        );
        if paused {
            self.command_position.finish_render(ticket);
            return;
        }
        let max_chunk_frames = self.render_limits.max_frames;
        let mut frame_offset = 0;
        while frame_offset < render_frames {
            let dispatch_sample = self.clock.current_samples() + frame_offset as u64;
            self.refresh_transition_times(dispatch_sample);
            let mut chunk_frames = (render_frames - frame_offset).min(max_chunk_frames);
            let boundaries = [
                self.scheduled_voices.next_dsp_sample(dispatch_sample),
                self.next_transport_sample(dispatch_sample),
                self.next_stop_sample(dispatch_sample),
                self.next_transition_sample(dispatch_sample),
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
                render_frame.saturating_add(frame_offset as u64),
            );
            frame_offset += chunk_frames;
        }
        self.reclaimer.retry_pending();
        self.diagnostics.record_render_cost(
            cost_window,
            stopwatch.elapsed(),
            render_frames,
            sample_rate,
        );
        self.command_position.finish_render(ticket);
    }

    fn render_chunk(
        &mut self,
        output: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        dispatch_sample: u64,
        render_frame: u64,
    ) {
        self.dispatch_scheduled_at(dispatch_sample);
        self.apply_transport_at(dispatch_sample);
        self.apply_stops_at(dispatch_sample);
        self.apply_transitions_at(dispatch_sample);
        self.prepare_groups(dispatch_sample, render_frame);
        self.select_physical_voices(dispatch_sample);
        self.prepare_reverb_zones(sample_rate);
        self.graph.solo =
            crate::mixer::solo::SoloRouting::prepare(&self.graph, &self.active_voices);
        let solo = self.graph.solo;
        self.graph
            .profile
            .begin(&self.graph.layout, &self.graph.buses);
        let sample_count = frames * channels;
        for bus in &mut self.graph.buses {
            bus.mix_buffer[..sample_count].fill(0.0);
        }

        if let Some(compensation) = &mut self.compensation {
            compensation.prepare(&self.graph, &self.active_voices, channels, sample_rate);
        }
        let listener = self.listeners;
        let speed_of_sound = self.speed_of_sound;
        let max_playback_rate = self.render_limits.max_playback_rate;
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
            render_samples: true,
            frames,
            channels,
            stereo_pair: (channels == 2)
                .then(|| self.mix_layout.stereo_pair())
                .flatten(),
            sample_rate,
            sample_count,
            max_playback_rate,
            dsp_sample: dispatch_sample,
            compensation_tail: 0,
            control_frame: 0,
        };

        let mut finished_voices = 0;
        for slot in active_voices.slots_mut() {
            let Some(voice) = slot.as_mut() else {
                continue;
            };
            if voice.preset_pending
                || voice
                    .group_start
                    .as_ref()
                    .is_some_and(|group| group.sample().is_none())
            {
                voice.report(
                    if voice.state == VoiceState::Paused {
                        crate::PlaybackState::Paused
                    } else {
                        crate::PlaybackState::Scheduled
                    },
                    dispatch_sample,
                );
                continue;
            }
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
                    _ if voice.physical_slot.is_none() => crate::PlaybackState::Virtualized,
                    _ => crate::PlaybackState::Playing,
                };
                voice.report(state, dispatch_sample);
                let spatial_state = voice
                    .physical_slot
                    .map(|slot| &mut self.spatial_voices[slot]);
                let compensation_tail = self
                    .compensation
                    .as_ref()
                    .filter(|_| voice.physical_slot.is_some())
                    .map_or(0, |c| c.voice_tail(voice, &self.graph.layout));
                if let Some(remaining) = &mut voice.tail_remaining {
                    *remaining = remaining
                        .saturating_add(compensation_tail)
                        .saturating_sub(voice.compensation_tail);
                }
                voice.compensation_tail = compensation_tail;
                scratch
                    .sidechain_inputs
                    .prepare(&voice.modulators, buses, dispatch_sample, frames);
                render_voice_to_scratch(
                    voice,
                    RenderCallbackShape {
                        render_samples: voice.physical_slot.is_some(),
                        compensation_tail,
                        ..shape
                    },
                    VoiceRenderContext {
                        listener: &listener,
                        buses,
                        compensation: voice.physical_slot.and_then(|slot| {
                            self.compensation.as_deref_mut()?.chain(
                                slot,
                                voice.id.0,
                                voice.routing_epoch,
                                dispatch_sample,
                            )
                        }),
                    },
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

            if let Some(voice) = slot.as_mut()
                && let VoiceSampleSource::Graph(graph) = &mut voice.sample_source
                && let Some(retired) = graph.take_retired()
            {
                reclaimer.defer(Reclaim::SourceGraph(retired));
            }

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
                if let Some(physical_slot) = slot.as_ref().expect("rendered voice").physical_slot {
                    routing::mix_voice_routes(
                        buses,
                        solo,
                        scratch,
                        slot.as_ref().expect("rendered voice"),
                        physical_slot,
                        RenderCallbackShape {
                            sample_count: rendered_samples,
                            ..shape
                        },
                        self.compensation.as_deref_mut(),
                    );
                }
                profile.voice(
                    slot.as_ref().expect("rendered voice"),
                    layout,
                    voice_stopwatch.elapsed(),
                );
            }

            if let Some(frame) = finished {
                let voice = slot.take().expect("rendered slot still contains its voice");
                voice.report(
                    if voice.state == VoiceState::Stopping || voice.transition_out {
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
        self.finish_transition_stops(dispatch_sample.saturating_add(frames as u64));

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
    context: VoiceRenderContext<'_>,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
    spatial_state: Option<&mut SpatialVoiceState>,
) -> VoiceRenderResult {
    let listener = context.listener;
    if voice.state == VoiceState::Paused || voice.state == VoiceState::Inactive {
        return VoiceRenderResult::Skipped;
    }
    if let Some(ambisonic) = &mut voice.ambisonic {
        if ambisonic.output_channels() != shape.channels {
            return VoiceRenderResult::Skipped;
        }
        ambisonic.configure_occlusion(&voice.listener_occlusion, shape.sample_rate);
        ambisonic.configure(listener, voice.listeners, voice.spatial.as_ref());
    }
    let modulation_before = transposition::prepare(voice, shape, scratch);

    if voice.tail_remaining.is_some() {
        scratch.clear();
        return process_voice(voice, shape, context, scratch, spatial_state, true, 0);
    }
    let clip_channels = usize::from(voice.clip_channels);
    if clip_channels == 0 {
        scratch.clear();
        return process_voice(voice, shape, context, scratch, spatial_state, true, 0);
    }
    if matches!(
        &voice.sample_source,
        VoiceSampleSource::Buffer(clip_data) if clip_data.len() / clip_channels == 0
    ) {
        scratch.clear();
        return process_voice(voice, shape, context, scratch, spatial_state, true, 0);
    }

    let decode_paths = voice
        .ambisonic
        .as_ref()
        .is_some_and(|value| value.requires_path_decode());
    let source_shape = if decode_paths {
        RenderCallbackShape {
            channels: 4,
            sample_count: shape.frames * 4,
            stereo_pair: None,
            ..shape
        }
    } else {
        shape
    };
    let result = if voice.tape.active
        || voice.tape.current != 1.0
        || voice
            .modulators
            .iter()
            .flatten()
            .any(|m| m.target() == crate::ModulationTarget::PlaybackRate)
    {
        playback_rate::render_playback_rate_source(
            voice,
            source_shape,
            listener,
            speed_of_sound,
            scratch,
        )
    } else {
        source::render_source(voice, source_shape, listener, speed_of_sound, scratch, None)
    };
    let (finished, underruns) = match result {
        source::SourceRenderResult::Finished => (true, 0),
        source::SourceRenderResult::Skipped => {
            if let Some(before) = modulation_before {
                voice.modulators = before;
            }
            return VoiceRenderResult::Skipped;
        }
        source::SourceRenderResult::Rendered {
            finished,
            underrun_frames,
        } => (finished, underrun_frames),
    };
    if decode_paths {
        voice
            .ambisonic
            .as_mut()
            .expect("prepared soundfield")
            .decode_paths(&scratch.channel_matched, &mut scratch.soundfield_decoded);
        std::mem::swap(
            &mut scratch.channel_matched,
            &mut scratch.soundfield_decoded,
        );
    }
    process_voice(
        voice,
        shape,
        context,
        scratch,
        spatial_state,
        finished,
        underruns,
    )
}

fn process_voice(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    context: VoiceRenderContext<'_>,
    scratch: &mut RenderScratch,
    spatial_state: Option<&mut SpatialVoiceState>,
    source_finished: bool,
    underrun_frames: u64,
) -> VoiceRenderResult {
    let listener = context.listener;
    scratch.effect_modulation.prepare_effects(
        &mut voice.modulators,
        shape.frames,
        shape.sample_rate,
        &scratch.sidechain_inputs,
    );
    let effect_tail = if spatial_state.is_some() {
        voice.effects.tail_frames(&voice.modulators)
    } else {
        0
    };
    if let Some(remaining) = &mut voice.tail_remaining {
        *remaining = remaining.saturating_add(effect_tail.saturating_sub(voice.effect_tail));
        voice.effect_tail = voice.effect_tail.max(effect_tail);
    } else {
        voice.effect_tail = effect_tail;
    }
    let source_end = source_finished
        .then(|| {
            let remaining = voice.tail_remaining.unwrap_or_else(|| {
                let spatial_tail = if voice.ambisonic.is_none()
                    && voice.spatial.is_some()
                    && scratch
                        .speaker_output
                        .as_ref()
                        .is_some_and(|layout| layout.channels == shape.channels)
                {
                    spatial_state.as_ref().map_or(0, |spatial_state| {
                        let spatial = voice.spatial.as_ref().expect("spatial voice");
                        let mix = listener.select(voice.listeners, spatial.position);
                        spatial_state.tail_frames(&mix, voice.spatializer.as_deref())
                    })
                } else {
                    0
                };
                (scratch.channel_matched.len() / shape.channels)
                    .saturating_add(voice.effect_tail)
                    .saturating_add(spatial_tail)
                    .saturating_add(shape.compensation_tail)
            });
            voice.tail_remaining = Some(remaining.saturating_sub(shape.frames));
            remaining
        })
        .filter(|end| *end <= shape.frames);
    scratch.channel_matched.resize(shape.sample_count, 0.0);
    if spatial_state.is_some() {
        voice.effects.process(
            &mut scratch.channel_matched,
            crate::dsp::chain::ProcessBlock {
                frames: shape.frames,
                channels: shape.channels,
                sample_rate: shape.sample_rate,
                dsp_sample: shape.dsp_sample,
            },
            voice
                .monitor
                .as_ref()
                .map(crate::VoiceMonitor::effect_meters),
            Some(&scratch.effect_modulation),
            |key| {
                context
                    .buses
                    .iter()
                    .find(|bus| bus.id == key)
                    .map(|bus| bus.sidechain_levels.input(shape.dsp_sample))
            },
            context.compensation,
        );
    }
    scratch.processed.resize(shape.sample_count, 0.0);
    let stop_end = (voice.state == VoiceState::Stopping)
        .then_some(voice.fade.remaining_samples() as usize)
        .filter(|frame| *frame <= shape.frames);
    let transition_end = voice
        .transition_out
        .then_some(voice.seek_ramp.remaining_samples() as usize)
        .filter(|frame| *frame <= shape.frames);
    let fade_end = stop_end.into_iter().chain(transition_end).min();
    if let Some(spatial_state) = spatial_state {
        apply_voice_gains(voice, shape, listener, scratch, spatial_state);
    } else {
        gains::advance_virtual_gains(voice, shape, scratch);
    }
    routing::prepare_send_modulation(voice, shape, scratch);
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
