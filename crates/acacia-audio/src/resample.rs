mod filter;
mod history;
mod rates;
pub(crate) use filter::Scratch as ResampleScratch;
pub(crate) use history::ResampleHistory;
pub(crate) use rates::SourceRates;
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
    pub(crate) mix_matrix: Option<&'a crate::ChannelMixMatrix>,
    pub(crate) render_samples: bool,
    pub(crate) history: &'a [f32],
    pub(crate) input_channels: usize,
    pub(crate) source_rate: SourceRates<'a>,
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

/// Return the source position immediately after the converted samples.
pub(crate) fn convert_source_format_into(
    input: &[f32],
    spec: ResampleSpec<'_>,
    output: &mut Vec<f32>,
    scratch: &mut ResampleScratch,
) -> f64 {
    let ResampleSpec {
        mix_matrix,
        render_samples,
        history,
        input_channels,
        source_rate,
        output_rate,
        source_phase,
        output_channels,
        max_output_frames,
    } = spec;
    output.clear();
    let source_phase = if source_phase.is_finite() {
        source_phase.max(0.0)
    } else {
        0.0
    };
    if input.is_empty()
        || input_channels == 0
        || input_channels > 8
        || output_channels == 0
        || output_rate == 0
        || mix_matrix.is_some_and(|matrix| {
            matrix.input_channels() != input_channels || matrix.output_channels() != output_channels
        })
        || !source_rate.valid(max_output_frames)
    {
        return source_phase;
    }
    let input_frames = input.len() / input_channels;
    if source_phase >= input_frames as f64 {
        return source_phase;
    }
    let frames =
        source_rate.output_frames(input_frames, source_phase, output_rate, max_output_frames);
    if frames == 0 {
        return source_phase;
    }
    let direct = source_rate.constant() == Some(f64::from(output_rate)) && source_phase == 0.0;
    output.resize(frames.saturating_mul(output_channels), 0.0);
    let mut filter = (!direct && render_samples).then(|| {
        filter::Filter::new(
            input,
            history,
            input_channels,
            source_rate.at(0) / f64::from(output_rate),
            scratch,
        )
    });
    let mut position = source_phase;
    let mut rendered = 0;
    for frame in 0..frames {
        let ratio = source_rate.at(frame) / f64::from(output_rate);
        if let Some(rate) = source_rate.constant() {
            position = source_phase + frame as f64 * (rate / f64::from(output_rate));
        }
        if position >= input_frames as f64 {
            break;
        }
        if render_samples {
            let samples = if direct
                || (source_rate.constant().is_none() && ratio == 1.0 && position.fract() == 0.0)
            {
                let mut samples = [0.0; 8];
                samples[..input_channels].copy_from_slice(
                    &input[position as usize * input_channels..][..input_channels],
                );
                samples
            } else {
                let filter = filter.as_mut().expect("non-unity conversion filter");
                filter.set_rate(ratio);
                filter.frame(position)
            };
            let destination = &mut output[frame * output_channels..][..output_channels];
            if let Some(matrix) = mix_matrix {
                matrix.process_frame(&samples[..input_channels], destination);
            } else {
                remix_frame(&samples[..input_channels], destination);
            }
        }
        position = if let Some(rate) = source_rate.constant() {
            snap_source_frame(source_phase + (frame + 1) as f64 * rate / f64::from(output_rate))
        } else {
            position.floor() + snap_source_frame(position.fract() + ratio)
        };
        rendered += 1;
    }
    output.truncate(rendered * output_channels);
    position
}

#[cfg(test)]
#[path = "tests/resample_quality.rs"]
mod quality;
