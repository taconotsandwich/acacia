use super::*;
use acacia_audio_core::ChannelMixMatrixInternal;
use acacia_audio_source_graph::runtime::replacement::GraphVoiceInternal;
pub(super) enum SourceRenderResult {
    Finished,
    Skipped,
    Rendered { finished: bool, underrun_frames: u64 },
}

pub(super) fn voice_doppler(voice: &ActiveVoice, listener: &ListenerSet, speed_of_sound: f32) -> f32 {
    match &voice.spatial {
        Some(spatial) => listener
            .select(voice.listeners, spatial.position)
            .dominant(spatial)
            .map_or(1.0, |(_, listener)| {
                doppler_pitch(
                    spatial.position,
                    spatial.velocity,
                    listener.state.position,
                    listener.state.velocity,
                    speed_of_sound,
                )
            }),
        None => 1.0,
    }
}

pub(super) fn render_source(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerSet,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
    rates: Option<&[f64]>,
) -> SourceRenderResult {
    if !voice.resample_history.supports(usize::from(voice.clip_channels)) {
        return SourceRenderResult::Skipped;
    }
    if voice
        .ambisonic
        .as_ref()
        .map(|value| value.matrix())
        .or(voice.mix_matrix.as_deref())
        .or(voice.default_mix_matrix.as_deref())
        .is_some_and(|matrix| {
            matrix.input_channels() != voice.mix_input_channels() || matrix.output_channels() != shape.channels
        })
    {
        return SourceRenderResult::Skipped;
    }
    if voice.time_stretch.is_some() {
        return super::time_stretch::render(voice, shape, listener, speed_of_sound, scratch, rates);
    }
    let clip_channels = usize::from(voice.clip_channels);
    let doppler = voice_doppler(voice, listener, speed_of_sound);
    let playback_rate = (voice.playback_rate * doppler).clamp(1.0 / 16.0, shape.max_playback_rate);
    let mut effective_src_rate = rates
        .and_then(|rates| rates.first().copied())
        .unwrap_or_else(|| effective_source_rate(voice.clip_sample_rate, playback_rate));
    let frame_channels = u64::from(voice.clip_channels);
    let progress_start = (voice.playback_position / frame_channels) as f64 + voice.resample_phase;
    let progress_loop = voice.loop_region.clone().or_else(|| {
        if let VoiceSampleSource::Buffer(data) = &voice.sample_source {
            voice.looping.then_some(0..(data.len() / clip_channels) as u64)
        } else {
            None
        }
    });
    let source_frames = source_frame_limit(voice, shape.frames);
    scratch.clear();

    let (source_finished, underrun_frames) = match &mut voice.sample_source {
        VoiceSampleSource::Midi(sampler) => {
            effective_src_rate = f64::from(shape.sample_rate);
            for frame in 0..source_frames {
                if sampler.finished() {
                    break;
                }
                let playback_rate = rates.map_or(playback_rate, |rates| {
                    (rates[frame] / f64::from(voice.clip_sample_rate)) as f32
                });
                let stereo = sampler.sample(shape.dsp_sample.saturating_add(frame as u64), playback_rate);
                mix_generated_frame(
                    &stereo,
                    shape.channels,
                    voice
                        .ambisonic
                        .as_ref()
                        .map(|value| value.matrix())
                        .or(voice.mix_matrix.as_deref())
                        .or(voice.default_mix_matrix.as_deref()),
                    &mut scratch.channel_matched,
                );
            }
            voice.playback_position = voice
                .playback_position
                .saturating_add((scratch.channel_matched.len() / shape.channels) as u64);
            sampler.publish();
            (sampler.finished(), 0)
        }
        VoiceSampleSource::Graph(graph) => {
            effective_src_rate = f64::from(shape.sample_rate);
            let mut finished = false;
            let mut underruns = 0u64;
            let mut sample = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let sample = &mut sample[..graph.channels()];
            for frame in 0..source_frames {
                let playback_rate = rates.map_or(playback_rate, |rates| {
                    (rates[frame] / f64::from(voice.clip_sample_rate)) as f32
                });
                let (ended, missing) =
                    graph.sample(shape.dsp_sample.saturating_add(frame as u64), playback_rate, sample);
                underruns = underruns.saturating_add(missing);
                mix_generated_frame(
                    sample,
                    shape.channels,
                    voice
                        .ambisonic
                        .as_ref()
                        .map(|value| value.matrix())
                        .or(voice.mix_matrix.as_deref())
                        .or(voice.default_mix_matrix.as_deref()),
                    &mut scratch.channel_matched,
                );
                finished = ended;
                if ended {
                    break;
                }
            }
            let frames = (scratch.channel_matched.len() / shape.channels) as u64;
            voice.playback_position = voice.playback_position.saturating_add(frames * frame_channels);
            (finished, underruns)
        }
        VoiceSampleSource::Granular(granular) => {
            effective_src_rate = f64::from(shape.sample_rate);
            for frame in 0..source_frames {
                if granular.finished() {
                    break;
                }
                let playback_rate = rates.map_or(playback_rate, |rates| {
                    (rates[frame] / f64::from(voice.clip_sample_rate)) as f32
                });
                let stereo = granular.sample(shape.sample_rate, playback_rate);
                mix_generated_frame(
                    &stereo,
                    shape.channels,
                    voice
                        .ambisonic
                        .as_ref()
                        .map(|value| value.matrix())
                        .or(voice.mix_matrix.as_deref())
                        .or(voice.default_mix_matrix.as_deref()),
                    &mut scratch.channel_matched,
                );
            }
            voice.playback_position = voice
                .playback_position
                .saturating_add((scratch.channel_matched.len() / shape.channels) as u64);
            granular.publish();
            (granular.finished(), 0)
        }
        VoiceSampleSource::Oscillator(oscillator) => {
            // Oscillators run directly at the output rate; playback rate changes their
            // frequency without changing elapsed playback time or resampling.
            effective_src_rate = f64::from(shape.sample_rate);
            for frame in 0..source_frames {
                let playback_rate = rates.map_or(playback_rate, |rates| {
                    (rates[frame] / f64::from(voice.clip_sample_rate)) as f32
                });
                let value = oscillator.sample(shape.sample_rate, playback_rate);
                mix_generated_frame(
                    &[value],
                    shape.channels,
                    voice
                        .ambisonic
                        .as_ref()
                        .map(|value| value.matrix())
                        .or(voice.mix_matrix.as_deref())
                        .or(voice.default_mix_matrix.as_deref()),
                    &mut scratch.channel_matched,
                );
            }
            voice.playback_position = voice.playback_position.saturating_add(source_frames as u64);
            (false, 0)
        }
        VoiceSampleSource::Buffer(clip_data) => {
            let total_frames = (clip_data.len() / clip_channels) as u64;
            let mut start_frame = voice.playback_position / frame_channels;
            let loop_start = voice.loop_region.as_ref().map_or(0, |region| region.start);
            let loop_end = voice.loop_region.as_ref().map_or(total_frames, |region| region.end);
            if voice.looping {
                if start_frame >= loop_end {
                    start_frame = loop_start + (start_frame - loop_start) % (loop_end - loop_start);
                }
            } else if start_frame >= total_frames {
                scratch.clear();
                return SourceRenderResult::Finished;
            }
            let source_rates = rates.map_or(effective_src_rate.into(), resample::SourceRates::PerFrame);
            // One output frame at the output's own rate, starting on a source
            // frame, is that source frame: no filter runs and one frame is read.
            let unity = source_frames == 1
                && shape.render_samples
                && shape.channels != 0
                && voice.resample_phase == 0.0
                && effective_src_rate > 0.0
                && effective_src_rate == f64::from(shape.sample_rate)
                && rates.is_none_or(|rates| !rates.is_empty());
            let input_frames = if unity {
                1
            } else {
                source_rates.input_frames(source_frames, voice.resample_phase, shape.sample_rate)
            };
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
                return SourceRenderResult::Finished;
            }
            let mix_matrix = voice
                .ambisonic
                .as_ref()
                .map(|value| value.matrix())
                .or(voice.mix_matrix.as_deref())
                .or(voice.default_mix_matrix.as_deref());
            let next_source_position = if unity {
                scratch.channel_matched.resize(shape.channels, 0.0);
                if let Some(matrix) = mix_matrix {
                    matrix.process_frame(&scratch.decoded, &mut scratch.channel_matched);
                } else {
                    resample::remix_frame(&scratch.decoded, &mut scratch.channel_matched);
                }
                1.0
            } else {
                convert_source_format_into(
                    &scratch.decoded,
                    ResampleSpec {
                        mix_matrix,
                        render_samples: shape.render_samples,
                        history: voice.resample_history.samples(),
                        input_channels: clip_channels,
                        source_rate: source_rates,
                        output_rate: shape.sample_rate,
                        source_phase: voice.resample_phase,
                        output_channels: shape.channels,
                        max_output_frames: source_frames,
                    },
                    &mut scratch.channel_matched,
                    &mut scratch.resample,
                )
            };
            let decoded_frames = scratch.decoded.len() / clip_channels;
            let consumed_frames = (next_source_position.floor() as usize).min(decoded_frames);
            voice
                .resample_history
                .advance(&scratch.decoded, consumed_frames, clip_channels);
            voice.resample_phase = next_source_position - consumed_frames as f64;
            let next_frame = start_frame.saturating_add(consumed_frames as u64);
            voice.playback_position = if voice.looping {
                if next_frame >= loop_end {
                    (loop_start + (next_frame - loop_start) % (loop_end - loop_start)) * frame_channels
                } else {
                    next_frame * frame_channels
                }
            } else {
                next_frame.min(total_frames) * frame_channels
            };
            (!voice.looping && next_frame >= total_frames, 0)
        }
        VoiceSampleSource::Stream(_) if effective_src_rate == 0.0 => {
            // A stopped tape holds the stream cursor and decoder ring, while
            // downstream effects continue to render their tails.
            scratch.channel_matched.resize(source_frames * shape.channels, 0.0);
            (false, 0)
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
                    return SourceRenderResult::Finished;
                }
                stream::StreamRenderResult::Skipped => return SourceRenderResult::Skipped,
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
    // After the event transport leaves this source, its remaining PCM is only
    // a fade tail. Do not advance the departed timeline or fire its markers.
    if let Some(monitor) = voice.monitor.as_ref().filter(|_| !voice.transition_out) {
        let rate = f64::from(voice.clip_sample_rate);
        let progress = acacia_audio_voice::voice::monitor::RenderProgress {
            start: progress_start / rate,
            end: ((voice.playback_position / frame_channels) as f64 + voice.resample_phase) / rate,
            step: effective_src_rate / f64::from(shape.sample_rate) / rate,
            frames: scratch.channel_matched.len() / shape.channels,
            dsp_sample: shape.dsp_sample,
            loop_region: progress_loop.map(|region| region.start as f64 / rate..region.end as f64 / rate),
            looping: voice.looping,
        };
        if let Some(rates) = rates.filter(|_| matches!(voice.sample_source, VoiceSampleSource::Buffer(_))) {
            record_playback_rate_progress(
                monitor,
                progress,
                rates,
                shape.sample_rate,
                rate,
                voice.marker_writer.as_mut(),
            );
        } else {
            monitor.record_progress(progress, voice.marker_writer.as_mut());
        }
    }
    SourceRenderResult::Rendered {
        finished: source_finished,
        underrun_frames,
    }
}

fn mix_generated_frame(
    source: &[f32],
    channels: usize,
    matrix: Option<&acacia_audio_core::AudioChannelMixMatrix>,
    output: &mut Vec<f32>,
) {
    let start = output.len();
    output.resize(start + channels, 0.0);
    let destination = &mut output[start..];
    if let Some(matrix) = matrix {
        matrix.process_frame(source, destination);
    } else if source.len() == 1 {
        destination.fill(source[0]);
    } else if channels == 1 {
        destination[0] = (source[0] + source[1]) * std::f32::consts::FRAC_1_SQRT_2;
    } else {
        destination[..2].copy_from_slice(source);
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
pub(super) fn effective_source_rate(clip_sample_rate: u32, playback_rate: f32) -> f64 {
    (f64::from(clip_sample_rate) * f64::from(playback_rate)).clamp(1.0, f64::from(u32::MAX))
}

fn record_playback_rate_progress(
    monitor: &acacia_audio_voice::voice::monitor::AudioVoiceMonitor,
    progress: acacia_audio_voice::voice::monitor::RenderProgress,
    rates: &[f64],
    output_rate: u32,
    clip_rate: f64,
    mut writer: Option<&mut acacia_audio_voice::voice::monitor::MarkerWriter>,
) {
    let mut position = progress.start * clip_rate;
    for (frame, rate) in rates.iter().take(progress.frames).enumerate() {
        let step = rate / f64::from(output_rate);
        let mut next = position.floor() + resample::snap_source_frame(position.fract() + step);
        if let Some(region) = progress.loop_region.as_ref().filter(|_| progress.looping) {
            let start = region.start * clip_rate;
            let end = region.end * clip_rate;
            if next >= end {
                next = start + (next - start) % (end - start);
            }
        } else {
            next = next.min(progress.end * clip_rate);
        }
        monitor.record_progress(
            acacia_audio_voice::voice::monitor::RenderProgress {
                start: position / clip_rate,
                end: if frame + 1 == progress.frames {
                    progress.end
                } else {
                    next / clip_rate
                },
                step: step / clip_rate,
                frames: 1,
                dsp_sample: progress.dsp_sample.saturating_add(frame as u64),
                loop_region: progress.loop_region.clone(),
                looping: progress.looping,
            },
            writer.as_deref_mut(),
        );
        position = next;
    }
}

#[cfg(test)]
#[path = "../../../tests/mixer/state/render/tape_progress.rs"]
mod tests;
