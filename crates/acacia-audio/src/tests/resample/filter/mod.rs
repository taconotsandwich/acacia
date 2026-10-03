use super::*;

#[test]
fn short_loop_windows_match_expanded_pcm_before_and_after_wrap() {
    for channels in [1, 2, 8] {
        for start in [0, 7] {
            for length in [1, 7, 63, 257] {
                let end = start + length;
                let input: Vec<_> = (0..(end + 13) * channels)
                    .map(|index| (index as f32 * 0.173).cos())
                    .collect();
                let history: Vec<_> = (0..HALF * channels)
                    .map(|index| (index as f32 * 0.071).sin())
                    .collect();
                let cycles = HALF.div_ceil(length) + 2;
                let mut expanded = input[..start * channels].to_vec();
                for _ in 0..cycles * 2 + 3 {
                    expanded.extend_from_slice(&input[start * channels..end * channels]);
                }
                for ratio in [0.25, 1.01, 4.1, 15.9] {
                    let mut actual_scratch = Scratch::default();
                    let mut expected_scratch = Scratch::default();
                    for wrapped in [false, true] {
                        for offset in [0, length / 2, length - 1] {
                            let position = (start + offset) as f64 + 0.37;
                            let expected_position = position
                                + if wrapped {
                                    (cycles * length) as f64
                                } else {
                                    0.0
                                };
                            let actual =
                                Filter::new(&input, &history, channels, ratio, &mut actual_scratch)
                                    .with_loop(Some(BufferedLoop {
                                        start,
                                        end,
                                        wrapped,
                                    }))
                                    .frame(position);
                            let expected = Filter::new(
                                &expanded,
                                &history,
                                channels,
                                ratio,
                                &mut expected_scratch,
                            )
                            .frame(expected_position);
                            assert_eq!(
                                actual[..channels],
                                expected[..channels],
                                "channels={channels} start={start} length={length} ratio={ratio} wrapped={wrapped} position={position}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn filter_reconstruction_keeps_phase_cache_valid_across_rate_changes() {
    let input: Vec<_> = (0..1024).map(|frame| (frame as f32 * 0.17).sin()).collect();
    let mut retained = Scratch::default();
    for ratio in [2.0, 3.0, 0.5, 1.0, 16.0, 16.01, 4.0, 0.75, 2.0] {
        let mut fresh = Scratch::default();
        for position in [190.0, 192.25, 193.25, 200.5, 201.5, 250.0] {
            let actual = Filter::new(&input, &[], 1, ratio, &mut retained).frame(position);
            let expected = Filter::new(&input, &[], 1, ratio, &mut fresh).frame(position);
            assert_eq!(actual, expected, "ratio={ratio} position={position}");
        }
    }
}

#[test]
fn vectorized_filter_matches_portable_channels_and_clip_edges() {
    prepare();
    if !Scratch::default().simd {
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
                portable_scratch.simd = false;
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
