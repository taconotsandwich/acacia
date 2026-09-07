pub(crate) fn snap_source_frame(position: f64) -> f64 {
    // A fractional resampling step can land a few ULPs from an integral source
    // frame. Share that boundary between playback, loop wrapping, and markers.
    let integer = position.round();
    if (position - integer).abs() <= 32.0 * f64::EPSILON * position.abs().max(1.0) {
        integer
    } else {
        position
    }
}

pub(crate) fn streaming_input_frames(
    output_frames: usize,
    source_phase: f64,
    src_rate: u32,
    dst_rate: u32,
) -> usize {
    if output_frames == 0 || src_rate == 0 || dst_rate == 0 {
        return 0;
    }
    if src_rate == dst_rate && source_phase == 0.0 {
        return output_frames;
    }

    let ratio = src_rate as f64 / dst_rate as f64;
    let last_output_position = source_phase + (output_frames - 1) as f64 * ratio;
    let next_output_position = source_phase + output_frames as f64 * ratio;
    let interpolation_frames = (last_output_position.floor() as usize).saturating_add(2);
    let retained_frames = (next_output_position.floor() as usize).saturating_add(1);
    interpolation_frames.max(retained_frames)
}

pub(crate) struct ResampleSpec {
    pub(crate) input_channels: usize,
    pub(crate) source_rate: u32,
    pub(crate) output_rate: u32,
    pub(crate) source_phase: f64,
    pub(crate) output_channels: usize,
    pub(crate) max_output_frames: usize,
}

pub(crate) fn convert_source_format_into(input: &[f32], spec: ResampleSpec, output: &mut Vec<f32>) {
    let ResampleSpec {
        input_channels,
        source_rate: src_rate,
        output_rate: dst_rate,
        source_phase,
        output_channels,
        max_output_frames,
    } = spec;
    output.clear();

    if input.is_empty()
        || input_channels == 0
        || output_channels == 0
        || src_rate == 0
        || dst_rate == 0
    {
        return;
    }

    let src_frames = input.len() / input_channels;
    let source_phase = if source_phase.is_finite() {
        source_phase.max(0.0)
    } else {
        0.0
    };
    if source_phase >= src_frames as f64 {
        return;
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let direct = src_rate == dst_rate && source_phase == 0.0;
    let dst_frames = if direct {
        src_frames
    } else {
        ((src_frames as f64 - source_phase) / ratio).ceil() as usize
    }
    .min(max_output_frames);
    output.resize(dst_frames.saturating_mul(output_channels), 0.0);

    for dst_frame in 0..dst_frames {
        let src_pos = source_phase + dst_frame as f64 * ratio;
        let src_frame_0 = (src_pos.floor() as usize).min(src_frames - 1);
        let frac = (src_pos - src_frame_0 as f64) as f32;
        let src_frame_1 = (src_frame_0 + 1).min(src_frames - 1);
        let output_start = dst_frame * output_channels;

        if input_channels == output_channels {
            for channel in 0..input_channels {
                output[output_start + channel] = interpolated_sample(
                    input,
                    input_channels,
                    src_frame_0,
                    src_frame_1,
                    channel,
                    frac,
                    direct,
                );
            }
        } else if input_channels == 1 {
            let sample = interpolated_sample(
                input,
                input_channels,
                src_frame_0,
                src_frame_1,
                0,
                frac,
                direct,
            );
            output[output_start..output_start + output_channels].fill(sample);
        } else if output_channels == 1 {
            let mut sum = 0.0;
            for channel in 0..input_channels {
                sum += interpolated_sample(
                    input,
                    input_channels,
                    src_frame_0,
                    src_frame_1,
                    channel,
                    frac,
                    direct,
                );
            }
            output[output_start] = sum / input_channels as f32;
        } else {
            for channel in 0..input_channels.min(output_channels) {
                output[output_start + channel] = interpolated_sample(
                    input,
                    input_channels,
                    src_frame_0,
                    src_frame_1,
                    channel,
                    frac,
                    direct,
                );
            }
        }
    }
}

fn interpolated_sample(
    input: &[f32],
    input_channels: usize,
    src_frame_0: usize,
    src_frame_1: usize,
    channel: usize,
    fraction: f32,
    direct: bool,
) -> f32 {
    let sample_0 = input[src_frame_0 * input_channels + channel];
    if direct {
        return sample_0;
    }
    let sample_1 = input[src_frame_1 * input_channels + channel];
    sample_0 + fraction * (sample_1 - sample_0)
}

#[cfg(test)]
#[path = "tests/resample_quality.rs"]
mod quality;
