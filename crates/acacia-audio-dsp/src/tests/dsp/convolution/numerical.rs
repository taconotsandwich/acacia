use super::*;

#[test]
fn wide_convolution_matches_independent_channels_and_resets_without_allocation() {
    for channels in [12, 64] {
        for ir_channels in [1, channels] {
            let input: Vec<_> = (0..129 * channels)
                .map(|index| (index as f32 * 0.0127).sin() * 0.25)
                .collect();
            let ir: Vec<_> = (0..35 * ir_channels)
                .map(|index| (index as f32 * 0.0721).cos() * 0.05)
                .collect();
            let expected = direct_convolution(&input, &ir, channels, ir_channels);
            let mut actual = input;
            actual.resize(expected.len(), 0.0);
            let mut silence = vec![0.0; actual.len()];
            let mut effect =
                ConvolutionReverb::new(17, channels, &acacia_audio_core::AudioMemory::default())
                    .unwrap();
            wet(&mut effect);
            effect.set_impulse_response(&ir, ir_channels).unwrap();
            let operations = measure_memory_operations(|| {
                process_in_chunks(&mut effect, &mut actual, channels, &[1, 17, 65]);
                effect.reset();
                process_in_chunks(&mut effect, &mut silence, channels, &[7, 31, 1]);
            });
            assert_close(&actual, &expected).unwrap();
            assert!(silence.iter().all(|sample| *sample == 0.0));
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            assert_eq!(effect.tail_samples(), 35);
            assert!(effect.set_impulse_response(&[1.0; 3], 3).is_err());
            assert_eq!(effect.tail_samples(), 35);
        }
    }
    for channels in [0, 65] {
        assert!(
            ConvolutionReverb::new(17, channels, &acacia_audio_core::AudioMemory::default())
                .unwrap()
                .set_impulse_response(&[1.0], 1)
                .is_err()
        );
    }
}

#[test]
fn partition_and_channel_matrix_matches_direct_convolution() {
    for max_frames in [0_usize, 1, 2, 3, 8, 31, 96, 256] {
        let partition_size = max_frames.max(1).next_power_of_two();
        for ir_frames in [
            1,
            partition_size,
            partition_size + 1,
            3 * partition_size + 5,
        ] {
            for (channels, ir_channels) in [(1, 1), (2, 1), (2, 2)] {
                let input = (0..(5 * partition_size + 13) * channels)
                    .map(|index| ((index * 29 % 89) as f32 - 44.0) / 80.0)
                    .collect::<Vec<_>>();
                let impulse_response = (0..ir_frames * ir_channels)
                    .map(|index| ((index * 47 % 101) as f32 - 50.0) / 100.0)
                    .collect::<Vec<_>>();
                let expected = direct_convolution(&input, &impulse_response, channels, ir_channels);
                let mut actual = input;
                actual.resize(expected.len(), 0.0);
                let mut effect = ConvolutionReverb::new(
                    max_frames,
                    channels,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
                wet(&mut effect);
                effect
                    .set_impulse_response(&impulse_response, ir_channels)
                    .unwrap();

                process_in_chunks(
                    &mut effect,
                    &mut actual,
                    channels,
                    &[1, partition_size + 1, 3, 2 * partition_size + 7],
                );
                assert_close(&actual, &expected).unwrap();
            }
        }
    }
}

#[test]
fn dc_nyquist_and_boundary_impulses_preserve_normalization_mix_and_gain() {
    let mut impulse_response = vec![0.0; 195];
    for (index, value) in [
        (0, 0.75),
        (63, -0.25),
        (64, 0.125),
        (65, -0.0625),
        (194, 0.5),
    ] {
        impulse_response[index] = value;
    }
    for signal in 0..3 {
        let input = (0..321)
            .map(|index| match signal {
                0 => 0.25,
                1 => {
                    if index % 2 == 0 {
                        0.25
                    } else {
                        -0.25
                    }
                }
                _ => {
                    if matches!(index, 0 | 63 | 64 | 127 | 128 | 320) {
                        0.5
                    } else {
                        0.0
                    }
                }
            })
            .collect::<Vec<_>>();
        let convolved = direct_convolution(&input, &impulse_response, 1, 1);
        for mix in [0.0, 0.35, 1.0] {
            for gain_db in [-6.0, 0.0, 6.0] {
                let mut effect =
                    ConvolutionReverb::new(64, 1, &acacia_audio_core::AudioMemory::default())
                        .unwrap();
                assert!(effect.set_param(ConvolutionReverb::MIX, mix.into()));
                assert!(effect.set_param(ConvolutionReverb::GAIN_DB, gain_db.into()));
                effect.set_impulse_response(&impulse_response, 1).unwrap();
                let gain = 10.0_f64.powf(f64::from(gain_db) / 20.0) as f32;
                let mut actual = input.clone();
                actual.resize(convolved.len() + 67, 0.0);
                let expected = actual
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, dry)| {
                        dry * (1.0 - mix)
                            + convolved.get(index).copied().unwrap_or(0.0) * gain * mix
                    })
                    .collect::<Vec<_>>();

                process_in_chunks(&mut effect, &mut actual, 1, &[1, 63, 65, 17, 129]);
                assert_close(&actual, &expected).unwrap();
            }
        }
    }
}

#[test]
fn reset_and_ir_replacement_discard_partial_blocks_and_delayed_spectra() {
    let mut effect =
        ConvolutionReverb::new(16, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    wet(&mut effect);
    effect.set_impulse_response(&[0.25; 74], 2).unwrap();
    let mut prefix = [0.5; 46];
    process_in_chunks(&mut effect, &mut prefix, 2, &[7, 16]);
    effect.reset();
    let mut silence = [0.0; 160];
    process_in_chunks(&mut effect, &mut silence, 2, &[3, 17]);
    assert_eq!(silence, [0.0; 160]);

    process_in_chunks(&mut effect, &mut prefix, 2, &[7, 16]);
    let impulse_response = [0.5, -0.25, 0.125];
    effect.set_impulse_response(&impulse_response, 1).unwrap();
    let input = [1.0, -0.5, 0.25, 0.75, -0.125, 0.5];
    let expected = direct_convolution(&input, &impulse_response, 2, 1);
    let mut actual = input.to_vec();
    actual.resize(expected.len(), 0.0);
    process_in_chunks(&mut effect, &mut actual, 2, &[1, 2]);
    assert_close(&actual, &expected).unwrap();
    assert_eq!(effect.tail_samples(), impulse_response.len());
}

#[test]
fn non_finite_and_overflowing_samples_are_flushed_without_callback_allocations() {
    for max_frames in [1, 2, 64] {
        for bad_sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX] {
            let mut effect =
                ConvolutionReverb::new(max_frames, 2, &acacia_audio_core::AudioMemory::default())
                    .unwrap();
            wet(&mut effect);
            effect.set_impulse_response(&[2.0, 0.5, -0.25], 1).unwrap();
            let mut samples = [bad_sample; 270];
            let operations = measure_memory_operations(|| {
                process_in_chunks(&mut effect, &mut samples, 2, &[1, 7, 65]);
            });
            assert!(samples.iter().all(|sample| sample.is_finite()));
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);

            effect.reset();
            let mut clean = [0.25, -0.5, 0.0, 0.0, 0.0, 0.0];
            process_in_chunks(&mut effect, &mut clean, 2, &[1, 2]);
            assert_close(&clean, &[0.5, -1.0, 0.125, -0.25, -0.0625, 0.125]).unwrap();
        }
    }
}
