use super::gains::apply_voice_gains;
use super::*;
use crate::mixer::compensation::LatencyCompensation;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;

use crate::mixer::graph::hdr::VoiceWindows;

use crate::mixer::reclaim::Reclaim;

use crate::mixer::solo::SoloRouting;

use crate::spatial::voice::SpatialVoiceState;

use acacia_audio_core::SpeakerLayoutInternal;
use acacia_audio_spatial::VoicePathsInternal;

enum VoiceRenderResult {
    Rendered {
        bus: BusId,
        finished: Option<usize>,
        underrun_frames: u64,
    },
    Skipped,
}

struct VoiceRenderContext<'a> {
    listener: &'a ListenerSet,
    buses: &'a [crate::mixer::bus::Bus],
    compensation: Option<crate::mixer::compensation::ChainCompensation<'a>>,
    reflections: Option<super::reflections::ReflectionPass<'a>>,
}

impl MixerEngine {
    /// Render every active voice in slot order, summing each into its buses
    /// before the next one starts.
    pub(super) fn render_voice_pass(
        &mut self,
        frames: usize,
        channels: usize,
        sample_rate: u32,
        dispatch_sample: u64,
    ) {
        let solo = self.graph.solo;
        let sample_count = frames * channels;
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
        let windows = self.graph.hdr.along(&layout.routes);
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
                        acacia_audio_voice::voice::monitor::PlaybackState::Paused
                    } else {
                        acacia_audio_voice::voice::monitor::PlaybackState::Scheduled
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
                    voice.report(
                        acacia_audio_voice::voice::monitor::PlaybackState::Paused,
                        dispatch_sample,
                    );
                    clear_contribution(voice);
                    continue;
                }
                let state = match voice.state {
                    VoiceState::Paused => acacia_audio_voice::voice::monitor::PlaybackState::Paused,
                    VoiceState::Stopping => {
                        acacia_audio_voice::voice::monitor::PlaybackState::Stopping
                    }
                    _ if voice.physical_slot.is_none() => {
                        acacia_audio_voice::voice::monitor::PlaybackState::Virtualized
                    }
                    _ => acacia_audio_voice::voice::monitor::PlaybackState::Playing,
                };
                voice.report(state, dispatch_sample);
                let spatial_state = voice
                    .physical_slot
                    .map(|slot| &mut self.spatial_voices[slot]);
                let compensation_tail = self
                    .compensation
                    .as_ref()
                    .filter(|_| voice.physical_slot.is_some())
                    .map_or(0, |c| c.voice_tail(voice, &self.graph.layout))
                    .saturating_add(
                        self.reflections
                            .as_deref()
                            .map_or(0, |reflections| reflections.voice_tail(voice)),
                    );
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
                        reflections: voice
                            .physical_slot
                            .and_then(|slot| self.reflections.as_deref_mut()?.pass(slot)),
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
                let voice = slot.as_mut().expect("rendered voice");
                mix_rendered_voice(
                    voice,
                    buses,
                    solo,
                    scratch,
                    RenderCallbackShape {
                        sample_count: rendered_samples,
                        ..shape
                    },
                    self.compensation.as_deref_mut(),
                    windows,
                );
                profile.voice(voice, layout, voice_stopwatch.elapsed());
            } else if let Some(voice) = slot.as_ref() {
                clear_contribution(voice);
            }

            if let Some(frame) = finished {
                let voice = slot.take().expect("rendered slot still contains its voice");
                voice.report(
                    if voice.state == VoiceState::Stopping || voice.transition_out {
                        acacia_audio_voice::voice::monitor::PlaybackState::Stopped
                    } else {
                        acacia_audio_voice::voice::monitor::PlaybackState::Finished
                    },
                    dispatch_sample.saturating_add(frame as u64),
                );
                reclaimer.defer(Reclaim::Voice(voice));
                finished_voices += 1;
            }
        }
        active_voices.record_removed_slots(finished_voices);
        self.finish_transition_stops(dispatch_sample.saturating_add(frames as u64));
    }
}

/// `scratch.processed` holds this voice's post-gain block and no bus has it yet.
/// Voices arrive here one at a time, so a gain that depends on the other voices
/// has to be known before the voice pass starts. Taps read the voice before the
/// HDR windows, whose gain every route of the voice then carries.
fn mix_rendered_voice(
    voice: &mut ActiveVoice,
    buses: &mut [Bus],
    solo: SoloRouting,
    scratch: &mut RenderScratch,
    shape: RenderCallbackShape,
    compensation: Option<&mut LatencyCompensation>,
    windows: VoiceWindows<'_>,
) {
    for tap in voice.pcm.iter_mut().flatten() {
        tap.analyze(
            &scratch.processed[..shape.sample_count],
            shape.channels,
            shape.sample_rate,
            shape.dsp_sample,
        );
    }
    if let Some(physical_slot) = voice.physical_slot {
        if windows.engaged() {
            let bus = buses
                .iter()
                .position(|bus| bus.id == voice.bus)
                .unwrap_or(0);
            let samples = shape.sample_count;
            windows.apply(bus, &mut scratch.processed[..samples], shape.channels);
            let pre_fader = samples.min(scratch.pre_fader.len());
            windows.apply(bus, &mut scratch.pre_fader[..pre_fader], shape.channels);
        }
        if let Some(monitor) = &voice.monitor {
            monitor.record_contribution(
                &scratch.channel_matched[..shape.sample_count],
                &scratch.processed[..shape.sample_count],
                shape.channels,
                shape.sample_rate,
            );
        }
        routing::mix_voice_routes(
            buses,
            solo,
            scratch,
            voice,
            physical_slot,
            shape,
            compensation,
        );
    } else {
        clear_contribution(voice);
    }
}

fn clear_contribution(voice: &ActiveVoice) {
    if let Some(monitor) = &voice.monitor {
        monitor.clear_contribution();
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
        ambisonic.configure_occlusion(
            &voice.paths.occlusion(&voice.listener_occlusion),
            shape.sample_rate,
        );
        let routed = voice.paths.listeners(listener);
        ambisonic.configure(
            routed.as_ref().unwrap_or(listener),
            voice.listeners,
            voice.spatial.as_ref(),
        );
    }
    let modulation_before = transposition::prepare(voice, shape, scratch);

    if voice.tail_remaining.is_some() {
        scratch.clear();
        return process_voice(voice, shape, context, scratch, spatial_state, true, 0);
    }
    if voice.frozen_while_virtual() {
        scratch.clear();
        return process_voice(voice, shape, context, scratch, spatial_state, false, 0);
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
        || voice.modulators.iter().flatten().any(|m| {
            m.target() == acacia_audio_voice::voice::modulation::ModulationTarget::PlaybackRate
        }) {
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
                        let routed = voice.paths.listeners(listener);
                        let mix = routed
                            .as_ref()
                            .unwrap_or(listener)
                            .select(voice.listeners, spatial.position);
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
                .map(acacia_audio_voice::voice::monitor::VoiceMonitor::effect_meters),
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
        let reflections = context
            .reflections
            .map(|pass| pass.prepare(voice, shape, scratch));
        apply_voice_gains(voice, shape, listener, scratch, spatial_state);
        if let Some(pass) = reflections {
            pass.mix(voice, shape, listener, scratch);
        }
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
