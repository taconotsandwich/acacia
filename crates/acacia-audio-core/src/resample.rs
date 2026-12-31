use crate::channels::matrix::ChannelMixMatrixInternal;
mod filter;
pub(crate) mod history;
mod rates;
pub(crate) use filter::BankCache;
pub use filter::BufferedLoop;
pub use filter::PreparedBank;
pub use filter::ResampleScratch;
pub use history::PreparedResampleHistory;
pub use history::ResampleHistory;
pub use rates::SourceRates;
pub const MAX_FILTER_LOOKAHEAD: usize = filter::HALF;

/// Random-access mono/stereo sampling through the same prepared filter used by
/// regular voices. The caller keeps position inside the validated PCM or loop.
pub fn buffered_frame(
    input: &[f32],
    channels: usize,
    position: f64,
    ratio: f64,
    loop_region: Option<BufferedLoop>,
    scratch: &mut ResampleScratch,
) -> [f32; 2] {
    if ratio == 1.0 && position.fract() == 0.0 {
        let start = position as usize * channels;
        return [input[start], input[start + channels - 1]];
    }
    let mut filter = filter::Filter::new(input, &[], channels, ratio, scratch).with_loop(loop_region);
    let frame = filter.frame(position);
    [frame[0], frame[channels - 1]]
}

pub fn filter_lookahead(source_rate: f64, output_rate: u32, phase: f64) -> usize {
    if source_rate == f64::from(output_rate) && phase == 0.0 {
        0
    } else {
        filter::HALF
    }
}

pub fn available_output_frames(input_frames: usize, phase: f64, source_rate: f64, output_rate: u32) -> usize {
    (((input_frames as f64 - phase).max(0.0) * f64::from(output_rate) / source_rate).ceil()) as usize
}

pub fn snap_source_frame(position: f64) -> f64 {
    // A fractional resampling step can land a few ULPs from an integral source
    // frame. Share that boundary between playback, loop wrapping, and markers.
    let integer = position.round();
    if (position - integer).abs() <= 32.0 * f64::EPSILON * position.abs().max(1.0) {
        integer
    } else {
        position
    }
}

/// The source frame and the phase past it one output frame later, `ratio`
/// source frames on. Kept apart from the whole frame, the phase is as precise
/// at the end of a block as at its start, so a block gives the same samples
/// and ends at the same place as its frames taken one at a time.
pub fn step_source_frame(source_frame: usize, phase: f64, ratio: f64) -> (usize, f64) {
    let next = snap_source_frame(phase + ratio);
    let whole = next.floor();
    (source_frame.saturating_add(whole as usize), next - whole)
}

pub fn streaming_input_frames(output_frames: usize, source_phase: f64, src_rate: f64, dst_rate: u32) -> usize {
    if output_frames == 0 || (!src_rate.is_finite() || src_rate <= 0.0) || dst_rate == 0 {
        return 0;
    }
    if src_rate == f64::from(dst_rate) && source_phase == 0.0 {
        return output_frames;
    }

    let ratio = src_rate / dst_rate as f64;
    let last_output_position = source_phase + (output_frames - 1) as f64 * ratio;
    let next_output_position = source_phase + output_frames as f64 * ratio;
    let interpolation_frames = (last_output_position.floor() as usize).saturating_add(filter::HALF + 1);
    let retained_frames = (next_output_position.floor() as usize).saturating_add(1);
    interpolation_frames.max(retained_frames)
}

pub struct ResampleSpec<'a> {
    pub mix_matrix: Option<&'a crate::AudioChannelMixMatrix>,
    pub render_samples: bool,
    pub history: &'a [f32],
    pub input_channels: usize,
    pub source_rate: SourceRates<'a>,
    pub output_rate: u32,
    pub source_phase: f64,
    pub output_channels: usize,
    pub max_output_frames: usize,
}

pub fn remix_frame(source: &[f32], destination: &mut [f32]) {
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
pub fn convert_source_format_into(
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
        || input_channels > crate::MAX_AUDIO_CHANNELS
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
    let frames = source_rate.output_frames(input_frames, source_phase, output_rate, max_output_frames);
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
    let mut source_frame = position.floor() as usize;
    let mut phase = position - position.floor();
    let mut rendered = 0;
    for frame in 0..frames {
        let ratio = source_rate.at(frame) / f64::from(output_rate);
        if let Some(rate) = source_rate.constant() {
            position = source_phase + frame as f64 * (rate / f64::from(output_rate));
            source_frame = position.floor() as usize;
            phase = position - position.floor();
        }
        if source_frame >= input_frames {
            break;
        }
        if render_samples {
            let destination = &mut output[frame * output_channels..][..output_channels];
            let direct = direct || (source_rate.constant().is_none() && ratio == 1.0 && phase == 0.0);
            if input_channels > 8 {
                convert_frame::<{ crate::MAX_AUDIO_CHANNELS }>(
                    input,
                    source_frame,
                    phase,
                    direct,
                    ratio,
                    input_channels,
                    mix_matrix,
                    filter.as_mut(),
                    destination,
                );
            } else {
                convert_frame::<8>(
                    input,
                    source_frame,
                    phase,
                    direct,
                    ratio,
                    input_channels,
                    mix_matrix,
                    filter.as_mut(),
                    destination,
                );
            }
        }
        position = if let Some(rate) = source_rate.constant() {
            snap_source_frame(source_phase + (frame + 1) as f64 * rate / f64::from(output_rate))
        } else {
            (source_frame, phase) = step_source_frame(source_frame, phase, ratio);
            source_frame as f64 + phase
        };
        rendered += 1;
    }
    output.truncate(rendered * output_channels);
    position
}

#[allow(clippy::too_many_arguments)]
fn convert_frame<const CAPACITY: usize>(
    input: &[f32],
    source_frame: usize,
    phase: f64,
    direct: bool,
    ratio: f64,
    channels: usize,
    matrix: Option<&crate::AudioChannelMixMatrix>,
    filter: Option<&mut filter::Filter<'_>>,
    destination: &mut [f32],
) {
    let mut samples = [0.0; CAPACITY];
    let samples = &mut samples[..channels];
    if direct {
        samples.copy_from_slice(&input[source_frame * channels..][..channels]);
    } else {
        let filter = filter.expect("non-unity conversion filter");
        filter.set_rate(ratio);
        if CAPACITY <= 8 {
            samples.copy_from_slice(&filter.frame_at(source_frame, phase)[..channels]);
        } else {
            filter.frame_into(source_frame, phase, samples);
        }
    }
    if let Some(matrix) = matrix {
        matrix.process_frame(samples, destination);
    } else {
        remix_frame(samples, destination);
    }
}

#[cfg(test)]
#[path = "tests/resample_quality.rs"]
mod quality;
