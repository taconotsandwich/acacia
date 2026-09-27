mod filter;
mod history;
pub(crate) use filter::Scratch as ResampleScratch;
pub(crate) use history::ResampleHistory;
pub(crate) const MAX_FILTER_LOOKAHEAD: usize = filter::HALF;

pub(crate) fn prepare_resampling() {
    filter::prepare();
}

pub(crate) fn filter_lookahead(source_rate: f64, output_rate: u32, phase: f64) -> usize {
    if source_rate == f64::from(output_rate) && phase == 0.0 {
        0
    } else {
        filter::HALF
    }
}

pub(crate) fn available_output_frames(
    input_frames: usize,
    phase: f64,
    source_rate: f64,
    output_rate: u32,
) -> usize {
    (((input_frames as f64 - phase).max(0.0) * f64::from(output_rate) / source_rate).ceil())
        as usize
}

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
    src_rate: f64,
    dst_rate: u32,
) -> usize {
    if output_frames == 0 || (!src_rate.is_finite() || src_rate <= 0.0) || dst_rate == 0 {
        return 0;
    }
    if src_rate == f64::from(dst_rate) && source_phase == 0.0 {
        return output_frames;
    }

    let ratio = src_rate / dst_rate as f64;
    let last_output_position = source_phase + (output_frames - 1) as f64 * ratio;
    let next_output_position = source_phase + output_frames as f64 * ratio;
    let interpolation_frames =
        (last_output_position.floor() as usize).saturating_add(filter::HALF + 1);
    let retained_frames = (next_output_position.floor() as usize).saturating_add(1);
    interpolation_frames.max(retained_frames)
}

pub(crate) struct ResampleSpec<'a> {
    pub(crate) history: &'a [f32],
    pub(crate) input_channels: usize,
    pub(crate) source_rate: f64,
    pub(crate) output_rate: u32,
    pub(crate) source_phase: f64,
    pub(crate) output_channels: usize,
    pub(crate) max_output_frames: usize,
}

pub(crate) fn remix_frame(source: &[f32], destination: &mut [f32]) {
    if source.len() == destination.len() {
        destination.copy_from_slice(source);
    } else if source.len() == 1 {
        destination.fill(source[0]);
    } else if destination.len() == 1 {
        destination[0] = source.iter().sum::<f32>() / source.len() as f32;
    } else {
        destination.fill(0.0);
        let count = source.len().min(destination.len());
        destination[..count].copy_from_slice(&source[..count]);
    }
}

pub(crate) fn convert_source_format_into(
    input: &[f32],
    spec: ResampleSpec<'_>,
    output: &mut Vec<f32>,
    scratch: &mut ResampleScratch,
) {
    let ResampleSpec {
        history,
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
        || input_channels > 8
        || output_channels == 0
        || (!src_rate.is_finite() || src_rate <= 0.0)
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
    let ratio = src_rate / dst_rate as f64;
    let direct = src_rate == f64::from(dst_rate) && source_phase == 0.0;
    let dst_frames = if direct {
        src_frames
    } else {
        ((src_frames as f64 - source_phase) / ratio).ceil() as usize
    }
    .min(max_output_frames);
    output.resize(dst_frames.saturating_mul(output_channels), 0.0);

    let mut filter =
        (!direct).then(|| filter::Filter::new(input, history, input_channels, ratio, scratch));

    for dst_frame in 0..dst_frames {
        let src_pos = source_phase + dst_frame as f64 * ratio;
        let frame = if direct {
            let mut frame = [0.0; 8];
            frame[..input_channels]
                .copy_from_slice(&input[dst_frame * input_channels..][..input_channels]);
            frame
        } else {
            filter
                .as_mut()
                .expect("non-unity conversion filter")
                .frame(src_pos)
        };
        let destination = &mut output[dst_frame * output_channels..][..output_channels];
        remix_frame(&frame[..input_channels], destination);
    }
}

#[cfg(test)]
#[path = "tests/resample_quality.rs"]
mod quality;
