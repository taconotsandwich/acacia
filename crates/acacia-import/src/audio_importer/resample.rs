//! Offline windowed-sinc sample-rate conversion for conversion profiles.

/// Sinc zero crossings on each side of a sample. Offline, so it can afford more
/// than the realtime filter.
const ZERO_CROSSINGS: f64 = 24.0;

/// Interleaved PCM at `to` Hz, its frame count `frames * to / from` rounded.
pub(super) fn resample(pcm: Vec<f32>, channels: usize, from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return pcm;
    }
    let frames = pcm.len() / channels;
    let output_frames =
        ((frames as u128 * u128::from(to) + u128::from(from) / 2) / u128::from(from)) as usize;
    let step = f64::from(from) / f64::from(to);
    // Below the source rate the filter narrows to the output's Nyquist.
    let cutoff = (f64::from(to) / f64::from(from)).min(1.0);
    let reach = ZERO_CROSSINGS / cutoff;
    let last = frames as i64 - 1;
    let mut output = Vec::with_capacity(output_frames * channels);
    let mut gains = Vec::new();
    for index in 0..output_frames {
        let position = index as f64 * step;
        let first = (position - reach).ceil() as i64;
        let end = (position + reach).floor() as i64;
        gains.clear();
        gains.extend((first..=end).map(|source| kernel(source as f64 - position, cutoff, reach)));
        let total: f64 = gains.iter().sum();
        for channel in 0..channels {
            let mut sum = 0.0;
            for (source, gain) in (first..=end).zip(&gains) {
                // The clip's edge samples hold outside it, so a constant stays
                // constant up to the first and last frame.
                let frame = source.clamp(0, last) as usize;
                sum += f64::from(pcm[frame * channels + channel]) * gain;
            }
            output.push((sum / total) as f32);
        }
    }
    output
}

/// A Blackman-windowed sinc at `distance` source frames from the centre.
fn kernel(distance: f64, cutoff: f64, reach: f64) -> f64 {
    use std::f64::consts::PI;

    let phase = (distance / reach + 1.0) * PI;
    let window = 0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos();
    let x = distance * cutoff * PI;
    let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
    sinc * window
}
