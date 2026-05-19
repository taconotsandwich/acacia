/// Linear resampling of interleaved audio data.
/// Returns new Vec<f32> with the resampled data.
pub fn linear_resample(input: &[f32], channels: u16, src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src_rate == dst_rate || input.is_empty() || channels == 0 {
        return input.to_vec();
    }

    let ch = channels as usize;
    let src_frames = input.len() / ch;
    let dst_frames = ((src_frames as f64 * dst_rate as f64) / src_rate as f64).ceil() as usize;
    let mut output = vec![0.0f32; dst_frames * ch];

    let ratio = src_rate as f64 / dst_rate as f64;

    for dst_frame in 0..dst_frames {
        let src_pos = dst_frame as f64 * ratio;
        let src_frame_0 = src_pos.floor() as usize;
        let frac = (src_pos - src_frame_0 as f64) as f32;
        let src_frame_1 = (src_frame_0 + 1).min(src_frames - 1);

        for c in 0..ch {
            let s0 = input[src_frame_0 * ch + c];
            let s1 = input[src_frame_1 * ch + c];
            output[dst_frame * ch + c] = s0 + frac * (s1 - s0);
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_resample() {
        let input: Vec<f32> = (0..64).map(|i| i as f32 / 64.0).collect();
        let output = linear_resample(&input, 1, 44100, 44100);
        assert_eq!(output.len(), input.len());
        for (a, b) in input.iter().zip(output.iter()) {
            assert!(
                (a - b).abs() < f32::EPSILON,
                "samples should be identical for same-rate resample"
            );
        }
    }

    #[test]
    fn upsample_doubles_frames() {
        let src_frames = 100usize;
        let channels = 1u16;
        let input: Vec<f32> = (0..src_frames)
            .map(|i| i as f32 / src_frames as f32)
            .collect();
        let output = linear_resample(&input, channels, 22050, 44100);
        let expected_frames = (src_frames as f64 * 44100.0 / 22050.0).ceil() as usize;
        assert_eq!(output.len(), expected_frames * channels as usize);
    }

    #[test]
    fn downsample_halves_frames() {
        let src_frames = 100usize;
        let channels = 1u16;
        let input: Vec<f32> = (0..src_frames)
            .map(|i| i as f32 / src_frames as f32)
            .collect();
        let output = linear_resample(&input, channels, 44100, 22050);
        let expected_frames = (src_frames as f64 * 22050.0 / 44100.0).ceil() as usize;
        assert_eq!(output.len(), expected_frames * channels as usize);
    }

    #[test]
    fn preserves_channel_count() {
        let channels = 2u16;
        let src_frames = 64usize;
        let input: Vec<f32> = (0..(src_frames * channels as usize))
            .map(|i| i as f32 / (src_frames * channels as usize) as f32)
            .collect();
        let output = linear_resample(&input, channels, 22050, 44100);
        assert_eq!(
            output.len() % channels as usize,
            0,
            "output length should be a multiple of channel count"
        );
        let output_frames = output.len() / channels as usize;
        let expected_frames = (src_frames as f64 * 44100.0 / 22050.0).ceil() as usize;
        assert_eq!(output_frames, expected_frames);
    }
}
