use super::*;

#[test]
fn vectorized_filter_matches_portable_channels_and_clip_edges() {
    prepare();
    if !Scratch::default().avx_fma {
        return;
    }
    for channels in [1, 2] {
        let history: Vec<_> = (0..HALF * channels)
            .map(|index| (index as f32 * 0.137).sin())
            .collect();
        for frames in [1, 7, 63, 127, 257, 1024] {
            let input: Vec<_> = (0..frames * channels)
                .map(|index| (index as f32 * 0.173).cos())
                .collect();
            for ratio in [0.25, 0.91875, 1.01, 3.9, 7.9, 15.9, 16.0] {
                let mut accelerated_scratch = Scratch::default();
                let mut accelerated =
                    Filter::new(&input, &history, channels, ratio, &mut accelerated_scratch);
                let mut portable_scratch = Scratch::default();
                portable_scratch.avx_fma = false;
                let mut portable =
                    Filter::new(&input, &history, channels, ratio, &mut portable_scratch);

                for frame in 0..frames {
                    let position = frame as f64 + 0.37;
                    let actual = accelerated.frame(position);
                    let expected = portable.frame(position);
                    for channel in 0..channels {
                        assert!(
                            (actual[channel] - expected[channel]).abs() < 3e-6,
                            "SIMD mismatch: channels={channels} frames={frames} ratio={ratio} position={position}"
                        );
                    }
                }
            }
        }
    }
}
