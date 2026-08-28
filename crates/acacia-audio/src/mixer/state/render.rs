use super::*;

mod resample;
use resample::{
    convert_source_format_into, resampled_frame_count, streaming_input_frames, ResampleSpec,
};

pub(super) enum VoiceRenderResult {
    Rendered(BusId),
    Finished,
    Skipped,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct VoiceBufferRequirements {
    pub(super) decoded_samples: usize,
    pub(super) channel_matched_samples: usize,
    pub(super) processed_samples: usize,
}

impl VoiceBufferRequirements {
    pub(super) fn include(&mut self, other: Self) {
        self.decoded_samples = self.decoded_samples.max(other.decoded_samples);
        self.channel_matched_samples = self
            .channel_matched_samples
            .max(other.channel_matched_samples);
        self.processed_samples = self.processed_samples.max(other.processed_samples);
    }
}

pub(super) struct ActiveVoiceParams {
    pub(super) id: VoiceId,
    pub(super) bus: BusId,
    pub(super) sample_source: VoiceSampleSource,
    pub(super) clip_sample_rate: u32,
    pub(super) clip_channels: u16,
    pub(super) start_frame: u64,
    pub(super) fade_in_samples: u32,
    pub(super) volume: f32,
    pub(super) pitch: f32,
    pub(super) pan: f32,
    pub(super) looping: bool,
    pub(super) spatial: Option<SpatialParams>,
}

#[derive(Clone, Copy)]
pub(super) struct RenderCallbackShape {
    pub(super) frames: usize,
    pub(super) channels: usize,
    pub(super) sample_rate: u32,
    pub(super) sample_count: usize,
}

pub(super) fn reserve_vec_capacity<T>(vec: &mut Vec<T>, capacity: usize) {
    if vec.capacity() < capacity {
        vec.reserve(capacity - vec.len());
    }
}

pub(super) fn reserve_hash_map_capacity<K: Eq + Hash, V>(map: &mut HashMap<K, V>, capacity: usize) {
    if map.capacity() < capacity {
        map.reserve(capacity.saturating_sub(map.len()));
    }
}

pub(super) fn pan_balance_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    if pan < 0.0 {
        (1.0, 1.0 + pan)
    } else {
        (1.0 - pan, 1.0)
    }
}

pub(super) fn new_active_voice(params: ActiveVoiceParams) -> ActiveVoice {
    ActiveVoice {
        id: params.id,
        sample_source: params.sample_source,
        clip_sample_rate: params.clip_sample_rate,
        clip_channels: params.clip_channels,
        playback_position: (params.start_frame as usize)
            .saturating_mul(params.clip_channels as usize),
        resample_phase: 0.0,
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

pub(super) fn active_voice_from_scheduled(command: AudioCommand) -> Option<(VoiceId, ActiveVoice)> {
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
        Some((voice_id, voice))
    } else {
        None
    }
}

pub(super) fn render_voice_to_scratch(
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
    if matches!(
        &voice.sample_source,
        VoiceSampleSource::Buffer(clip_data) if clip_data.len() / clip_channels == 0
    ) {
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
    let requirements = buffer_requirements_for_shape(
        source_frames_needed,
        clip_channels,
        effective_src_rate,
        shape.channels,
        shape.sample_rate,
        shape.sample_count,
    );
    if matches!(&voice.sample_source, VoiceSampleSource::Stream(_)) {
        scratch.prepare_for_stream_samples();
    } else {
        scratch.prepare_for_voice_samples(requirements);
    }

    // Pull either source and feed it through the same sample-rate and channel
    // conversion, pitch, fades, and spatial processing path.
    let stream_finished = match &mut voice.sample_source {
        VoiceSampleSource::Buffer(clip_data) => {
            let mut pos = voice.playback_position;
            let mut frames_decoded = 0;

            while frames_decoded < source_frames_needed {
                if pos >= clip_data.len() {
                    if voice.looping {
                        pos = 0;
                    } else {
                        break;
                    }
                }
                let remaining_in_clip = clip_data.len() - pos;
                let needed_samples = (source_frames_needed - frames_decoded) * clip_channels;
                let to_copy = remaining_in_clip.min(needed_samples);
                scratch
                    .decoded
                    .extend_from_slice(&clip_data[pos..pos + to_copy]);
                pos += to_copy;
                frames_decoded += to_copy / clip_channels;
            }

            voice.playback_position = pos;
            if scratch.decoded.is_empty() {
                return VoiceRenderResult::Finished;
            }
            convert_source_format_into(
                &scratch.decoded,
                ResampleSpec {
                    input_channels: clip_channels,
                    source_rate: effective_src_rate,
                    output_rate: shape.sample_rate,
                    source_phase: 0.0,
                    output_channels: shape.channels,
                    max_output_frames: shape.frames,
                },
                &mut scratch.channel_matched,
            );
            false
        }
        VoiceSampleSource::Stream(stream) => {
            match stream.synchronize_resample_generation() {
                Some(true) => voice.resample_phase = 0.0,
                Some(false) => {}
                None => {
                    voice.resample_phase = 0.0;
                    return VoiceRenderResult::Skipped;
                }
            }
            let source_frames_needed = streaming_input_frames(
                shape.frames,
                voice.resample_phase,
                effective_src_rate,
                shape.sample_rate,
            );
            let read = stream.pull_resample_input(source_frames_needed);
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
                return VoiceRenderResult::Rendered(voice.bus);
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
            let missing_output_frames = shape.frames.saturating_sub(rendered_frames);
            stream.record_resample_underrun(
                missing_output_frames,
                effective_src_rate,
                shape.sample_rate,
            );
            let rate_ratio = effective_src_rate as f64 / shape.sample_rate as f64;
            let next_source_position = voice.resample_phase + rendered_frames as f64 * rate_ratio;
            let consumed_frames = (next_source_position.floor() as usize).min(decoded_frames);
            voice.resample_phase = next_source_position - consumed_frames as f64;
            stream.discard_resample_input(consumed_frames);
            stream.resample_input_drained()
        }
    };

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

    // A drained stream finishes in the callback that played its final frames;
    // a buffer retains its existing finish-on-the-next-callback semantics.
    if stream_finished || (voice.state == VoiceState::Stopping && voice.fade.is_complete()) {
        scratch.finished_voices.push(voice_id);
    }

    VoiceRenderResult::Rendered(voice.bus)
}

pub(super) fn command_buffer_requirements(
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
            VoiceBufferSource::new(*clip_sample_rate, *clip_channels, *pitch, spatial.is_some()),
            frames,
            channels,
            sample_rate,
            sample_count,
        ),
        AudioCommand::PlayStream {
            stream,
            pitch,
            spatial,
            ..
        } => voice_buffer_requirements(
            VoiceBufferSource::new(
                stream.sample_rate(),
                stream.channels(),
                *pitch,
                spatial.is_some(),
            ),
            frames,
            channels,
            sample_rate,
            sample_count,
        ),
        _ => VoiceBufferRequirements::default(),
    }
}

#[derive(Clone, Copy)]
pub(super) struct VoiceBufferSource {
    clip_sample_rate: u32,
    clip_channels: u16,
    pitch: f32,
    spatial: bool,
}

impl VoiceBufferSource {
    pub(super) fn new(
        clip_sample_rate: u32,
        clip_channels: u16,
        pitch: f32,
        spatial: bool,
    ) -> Self {
        Self {
            clip_sample_rate,
            clip_channels,
            pitch,
            spatial,
        }
    }
}

pub(super) fn voice_buffer_requirements(
    source: VoiceBufferSource,
    frames: usize,
    channels: usize,
    sample_rate: u32,
    sample_count: usize,
) -> VoiceBufferRequirements {
    let clip_channels = source.clip_channels as usize;
    if clip_channels == 0 || channels == 0 || frames == 0 {
        return VoiceBufferRequirements::default();
    }

    // Spatial voices gain a runtime doppler pitch shift that `doppler_pitch`
    // clamps to at most 2.0, so reserve exactly 2x pitch headroom for them.
    let pitch = if source.spatial {
        source.pitch * 2.0
    } else {
        source.pitch
    };
    let pitch = pitch.max(0.01);
    let source_frames_needed =
        if source.clip_sample_rate == sample_rate && (pitch - 1.0).abs() < 0.001 {
            frames
        } else {
            let rate_ratio = source.clip_sample_rate as f64 / sample_rate as f64;
            ((frames as f64) * rate_ratio * pitch as f64).ceil() as usize
        };
    buffer_requirements_for_shape(
        source_frames_needed,
        clip_channels,
        effective_source_rate(source.clip_sample_rate, pitch),
        channels,
        sample_rate,
        sample_count,
    )
}

pub(super) fn buffer_requirements_for_shape(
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
    VoiceBufferRequirements {
        decoded_samples,
        channel_matched_samples: resampled_frames.saturating_mul(output_channels),
        processed_samples: output_samples,
    }
}

pub(super) fn effective_source_rate(clip_sample_rate: u32, pitch: f32) -> u32 {
    ((clip_sample_rate as f64 * pitch as f64) as u32).max(1)
}

pub(super) fn mix_add_to_len(destination: &mut [f32], source: &[f32], max_len: usize) {
    let len = destination.len().min(source.len()).min(max_len);
    for (dst, src) in destination[..len].iter_mut().zip(source[..len].iter()) {
        *dst += *src;
    }
}
