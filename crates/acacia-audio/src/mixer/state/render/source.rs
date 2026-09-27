use super::*;

pub(super) enum SourceRenderResult {
    Finished,
    Skipped,
    Rendered {
        finished: bool,
        underrun_frames: u64,
    },
}

pub(super) fn render_pitch_source(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
) -> SourceRenderResult {
    if !matches!(voice.sample_source, VoiceSampleSource::Stream(_)) {
        return render_pitch_block(voice, shape, listener, speed_of_sound, scratch);
    }
    scratch.pitch_source.clear();
    let frames = if voice.state == VoiceState::Stopping {
        shape.frames.min(voice.fade.remaining_samples() as usize)
    } else {
        shape.frames
    };
    let base_pitch = voice.pitch;
    let mut finished = false;
    let mut underruns = 0;
    for frame in 0..frames {
        let before = voice.modulators;
        let ratio: f32 = voice
            .modulators
            .iter_mut()
            .enumerate()
            .filter_map(|(slot, m)| m.as_mut().map(|m| (slot, m)))
            .filter(|(_, m)| m.target() == crate::ModulationTarget::Pitch)
            .map(|(slot, m)| {
                m.next(
                    shape.sample_rate,
                    scratch.sidechain_inputs.level(slot, frame),
                )
            })
            .product();
        voice.pitch = base_pitch * ratio;
        let result = render_source(
            voice,
            RenderCallbackShape {
                frames: 1,
                sample_count: shape.channels,
                dsp_sample: shape.dsp_sample.saturating_add(frame as u64),
                ..shape
            },
            listener,
            speed_of_sound,
            scratch,
            None,
        );
        voice.pitch = base_pitch;
        match result {
            SourceRenderResult::Finished => {
                finished = true;
                break;
            }
            SourceRenderResult::Skipped => {
                // Stream flushes may invalidate this source sample. Keep phase
                // until a sample can be rendered from the new generation.
                voice.modulators = before;
                if frame == 0 {
                    return SourceRenderResult::Skipped;
                }
            }
            SourceRenderResult::Rendered {
                finished: ended,
                underrun_frames,
            } => {
                finished = ended;
                underruns += underrun_frames;
                scratch
                    .pitch_source
                    .extend_from_slice(&scratch.channel_matched);
                if finished {
                    break;
                }
            }
        }
        scratch
            .pitch_source
            .resize((frame + 1) * shape.channels, 0.0);
    }
    std::mem::swap(&mut scratch.pitch_source, &mut scratch.channel_matched);
    SourceRenderResult::Rendered {
        finished,
        underrun_frames: underruns,
    }
}

fn render_pitch_block(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
) -> SourceRenderResult {
    let mut rates = std::mem::take(&mut scratch.pitch_rates);
    rates.clear();
    let doppler = voice_doppler(voice, listener, speed_of_sound);
    let frames = if voice.state == VoiceState::Stopping {
        shape.frames.min(voice.fade.remaining_samples() as usize)
    } else {
        shape.frames
    };
    for frame in 0..frames {
        let ratio: f32 = voice
            .modulators
            .iter_mut()
            .enumerate()
            .filter_map(|(slot, m)| m.as_mut().map(|m| (slot, m)))
            .filter(|(_, m)| m.target() == crate::ModulationTarget::Pitch)
            .map(|(slot, m)| {
                m.next(
                    shape.sample_rate,
                    scratch.sidechain_inputs.level(slot, frame),
                )
            })
            .product();
        let pitch = (voice.pitch * ratio * doppler).clamp(1.0 / 16.0, shape.max_pitch);
        rates.push(effective_source_rate(voice.clip_sample_rate, pitch));
    }
    let result = render_source(
        voice,
        shape,
        listener,
        speed_of_sound,
        scratch,
        Some(&rates),
    );
    scratch.pitch_rates = rates;
    result
}

fn voice_doppler(voice: &ActiveVoice, listener: &ListenerState, speed_of_sound: f32) -> f32 {
    match &voice.spatial {
        Some(spatial) => doppler_pitch(
            spatial.position,
            spatial.velocity,
            listener.position,
            listener.velocity,
            speed_of_sound,
        ),
        None => 1.0,
    }
}

pub(super) fn render_source(
    voice: &mut ActiveVoice,
    shape: RenderCallbackShape,
    listener: &ListenerState,
    speed_of_sound: f32,
    scratch: &mut RenderScratch,
    rates: Option<&[f64]>,
) -> SourceRenderResult {
    let stop_frame =
        (voice.state == VoiceState::Stopping).then_some(voice.fade.remaining_samples() as usize);
    let clip_channels = usize::from(voice.clip_channels);
    let doppler = voice_doppler(voice, listener, speed_of_sound);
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
        VoiceSampleSource::Granular(granular) => {
            effective_src_rate = f64::from(shape.sample_rate);
            for frame in 0..source_frames {
                if granular.finished() {
                    break;
                }
                let pitch = rates.map_or(pitch, |rates| {
                    (rates[frame] / f64::from(voice.clip_sample_rate)) as f32
                });
                let stereo = granular.sample(shape.sample_rate, pitch);
                if shape.channels == 1 {
                    scratch
                        .channel_matched
                        .push((stereo[0] + stereo[1]) * std::f32::consts::FRAC_1_SQRT_2);
                } else {
                    scratch.channel_matched.extend_from_slice(&stereo);
                    scratch
                        .channel_matched
                        .extend(std::iter::repeat_n(0.0, shape.channels - 2));
                }
            }
            voice.playback_position = voice
                .playback_position
                .saturating_add((scratch.channel_matched.len() / shape.channels) as u64);
            granular.publish();
            (granular.finished(), 0)
        }
        VoiceSampleSource::Oscillator(oscillator) => {
            // Oscillators run directly at the output rate; pitch changes their
            // frequency without changing elapsed playback time or resampling.
            effective_src_rate = f64::from(shape.sample_rate);
            for frame in 0..source_frames {
                let pitch = rates.map_or(pitch, |rates| {
                    (rates[frame] / f64::from(voice.clip_sample_rate)) as f32
                });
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
                return SourceRenderResult::Finished;
            }
            let source_rates =
                rates.map_or(effective_src_rate.into(), resample::SourceRates::PerFrame);
            let input_frames =
                source_rates.input_frames(source_frames, voice.resample_phase, shape.sample_rate);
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
            let next_source_position = convert_source_format_into(
                &scratch.decoded,
                ResampleSpec {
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
            );
            let decoded_frames = scratch.decoded.len() / clip_channels;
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
    if let Some(monitor) = &voice.monitor {
        let rate = f64::from(voice.clip_sample_rate);
        let progress = crate::voice::monitor::RenderProgress {
            start: progress_start / rate,
            end: ((voice.playback_position / frame_channels) as f64 + voice.resample_phase) / rate,
            step: effective_src_rate / f64::from(shape.sample_rate) / rate,
            frames: scratch.channel_matched.len() / shape.channels,
            dsp_sample: shape.dsp_sample,
            loop_region: progress_loop
                .map(|region| region.start as f64 / rate..region.end as f64 / rate),
            looping: voice.looping,
        };
        if let Some(rates) =
            rates.filter(|_| matches!(voice.sample_source, VoiceSampleSource::Buffer(_)))
        {
            record_pitch_progress(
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

fn record_pitch_progress(
    monitor: &crate::VoiceMonitor,
    progress: crate::voice::monitor::RenderProgress,
    rates: &[f64],
    output_rate: u32,
    clip_rate: f64,
    mut writer: Option<&mut crate::voice::monitor::MarkerWriter>,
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
            crate::voice::monitor::RenderProgress {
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
