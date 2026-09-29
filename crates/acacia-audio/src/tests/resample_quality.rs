use super::*;

#[test]
fn wide_resampling_matches_independent_mono_channels_at_edges_and_fractional_phases() {
    prepare_resampling();
    for channels in [12, crate::MAX_AUDIO_CHANNELS] {
        let input: Vec<_> = (0..1024)
            .flat_map(|frame| {
                (0..channels)
                    .map(move |channel| (frame as f32 * 0.03 + channel as f32 * 0.1).sin() * 0.5)
            })
            .collect();
        let history: Vec<_> = input[..128 * channels].iter().map(|value| -value).collect();
        for ratio in [1.0, 0.91875, 4.0] {
            for phase in [0.0, 0.37, 950.5] {
                let mut scratch = ResampleScratch::default();
                let mut actual = Vec::with_capacity(97 * channels);
                let memory = crate::test_allocation::measure_memory_operations(|| {
                    convert_source_format_into(
                        &input,
                        ResampleSpec {
                            mix_matrix: None,
                            render_samples: true,
                            history: &history,
                            input_channels: channels,
                            output_channels: channels,
                            source_rate: (48_000.0 * ratio).into(),
                            output_rate: 48_000,
                            source_phase: phase,
                            max_output_frames: 97,
                        },
                        &mut actual,
                        &mut scratch,
                    );
                });
                assert_eq!((memory.allocations, memory.deallocations), (0, 0));
                assert!(!actual.is_empty());
                for channel in 0..channels {
                    let input: Vec<_> = input
                        .chunks_exact(channels)
                        .map(|frame| frame[channel])
                        .collect();
                    let history: Vec<_> = history
                        .chunks_exact(channels)
                        .map(|frame| frame[channel])
                        .collect();
                    let mut reference = Vec::with_capacity(97);
                    convert_source_format_into(
                        &input,
                        ResampleSpec {
                            mix_matrix: None,
                            render_samples: true,
                            history: &history,
                            input_channels: 1,
                            output_channels: 1,
                            source_rate: (48_000.0 * ratio).into(),
                            output_rate: 48_000,
                            source_phase: phase,
                            max_output_frames: 97,
                        },
                        &mut reference,
                        &mut scratch,
                    );
                    assert_eq!(reference.len(), actual.len() / channels);
                    for (frame, expected) in actual.chunks_exact(channels).zip(reference) {
                        assert!(
                            (frame[channel] - expected).abs() < 3e-6,
                            "channel={channel} ratio={ratio} phase={phase}"
                        );
                    }
                }
            }
        }
    }
}

fn tone(rate: u32, frequency: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| (std::f64::consts::TAU * frequency * i as f64 / f64::from(rate)).sin() as f32)
        .collect()
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}

#[test]
fn rapidly_changing_rates_and_phases_match_fresh_filter_state() {
    let input = tone(48_000, 3210.0, 1024);
    let history = tone(48_000, 777.0, 256);
    let mut reused = ResampleScratch::default();
    for ratio in [
        0.5, 1.0, 1.001, 3.99, 4.01, 7.99, 8.01, 16.0, 24.0, 4.01, 1.001,
    ] {
        for phase in [0.0, 0.125, 0.99, 0.5, 0.125] {
            let convert = |scratch: &mut ResampleScratch| {
                let mut output = Vec::with_capacity(8);
                convert_source_format_into(
                    &input,
                    ResampleSpec {
                        mix_matrix: None,
                        render_samples: true,
                        history: &history,
                        input_channels: 1,
                        source_rate: (48_000.0 * ratio).into(),
                        output_rate: 48_000,
                        source_phase: phase,
                        output_channels: 1,
                        max_output_frames: 8,
                    },
                    &mut output,
                    scratch,
                );
                output
            };
            assert_eq!(
                convert(&mut reused),
                convert(&mut ResampleScratch::default())
            );
        }
    }
}

#[test]
fn response_matches_analytic_bandlimited_signals_and_rejects_aliases() {
    prepare_resampling();
    let mut scratch = ResampleScratch::default();
    for (source_rate, output_rate, frequency) in [
        (8_000, 48_000, 1_000.0),
        (44_100, 48_000, 1_000.0),
        (44_100, 48_000, 15_000.0),
        (48_000, 44_100, 1_000.0),
        (48_000, 44_100, 23_000.0),
        (96_000, 48_000, 10_000.0),
        (96_000, 48_000, 30_000.0),
        (192_000, 48_000, 30_000.0),
        (384_000, 48_000, 10_000.0),
        (384_000, 48_000, 30_000.0),
        (768_000, 48_000, 10_000.0),
        (768_000, 48_000, 30_000.0),
        (763_200, 48_000, 10_000.0),
        (763_200, 48_000, 30_000.0),
    ] {
        let input = tone(source_rate, frequency, source_rate as usize / 5);
        let frames = output_rate as usize / 5;
        let mut actual = Vec::with_capacity(frames);
        convert_source_format_into(
            &input,
            ResampleSpec {
                mix_matrix: None,
                render_samples: true,
                history: &[],
                input_channels: 1,
                source_rate: f64::from(source_rate).into(),
                output_rate,
                source_phase: 0.0,
                output_channels: 1,
                max_output_frames: frames,
            },
            &mut actual,
            &mut scratch,
        );
        assert_eq!(actual.len(), frames);
        assert!(actual.iter().all(|x| x.is_finite()));
        let rejected = frequency >= f64::from(source_rate.min(output_rate)) * 0.5;
        let expected = if rejected {
            vec![0.0; frames]
        } else {
            tone(output_rate, frequency, frames)
        };
        let margin = 128
            + (filter::HALF as f64 * f64::from(output_rate) / f64::from(source_rate)).ceil()
                as usize;
        let measured = &actual[margin..frames - margin];
        let reference = &expected[margin..frames - margin];
        let error: Vec<_> = measured.iter().zip(reference).map(|(a, b)| a - b).collect();
        let gain_db = 20.0
            * (rms(measured) / std::f64::consts::FRAC_1_SQRT_2)
                .max(1e-12)
                .log10();
        let error_db = 20.0
            * (rms(&error) / std::f64::consts::FRAC_1_SQRT_2)
                .max(1e-12)
                .log10();
        println!(
            "RESAMPLE source={source_rate} output={output_rate} tone_hz={frequency} stopband={rejected} gain_db={gain_db:.2} error_db={error_db:.2}"
        );
        if rejected {
            assert!(gain_db < -60.0, "alias rejection: {gain_db} dB");
        } else {
            assert!(gain_db.abs() < 0.1, "passband gain: {gain_db} dB");
            assert!(error_db < -45.0, "conversion error: {error_db} dB");
        }
    }
}

#[test]
#[ignore = "resampling callback cost measurement: run explicitly on the build host"]
fn measure_sixty_four_stereo_conversions_per_callback() {
    use crate::test_allocation::measure_memory_operations;
    prepare_resampling();
    let mut scratch = ResampleScratch::default();
    for source_rate in [44_100, 96_000, 192_000, 763_200, 765_017, 768_000] {
        let input =
            vec![0.25; streaming_input_frames(512, 0.37, f64::from(source_rate), 48_000) * 2];
        let mut output = Vec::with_capacity(1024);
        let mut maximum = std::time::Duration::ZERO;
        let operations = measure_memory_operations(|| {
            for _ in 0..8 {
                let start = std::time::Instant::now();
                for _ in 0..64 {
                    convert_source_format_into(
                        std::hint::black_box(&input),
                        ResampleSpec {
                            mix_matrix: None,
                            render_samples: true,
                            history: &[],
                            input_channels: 2,
                            source_rate: f64::from(source_rate).into(),
                            output_rate: 48_000,
                            source_phase: 0.37,
                            output_channels: 2,
                            max_output_frames: 512,
                        },
                        &mut output,
                        &mut scratch,
                    );
                    std::hint::black_box(&output);
                }
                maximum = maximum.max(start.elapsed());
            }
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        assert_eq!(output.len(), 1024);
        println!(
            "RESAMPLE_CALLBACK voices=64 channels=2 frames=512 source={source_rate} output=48000 max_ms={:.3}",
            maximum.as_secs_f64() * 1000.0
        );
    }
}

#[test]
fn filter_history_preserves_signal_across_callback_sizes_and_pitch_changes() {
    prepare_resampling();
    let mut scratch = ResampleScratch::default();
    for channels in [1, 2, 6, 8] {
        let input: Vec<_> = (0..32_000)
            .flat_map(|frame| {
                (0..channels).map(move |channel| {
                    (std::f64::consts::TAU * (700.0 + channel as f64 * 113.0) * frame as f64
                        / 48_000.0)
                        .sin() as f32
                        * 0.25
                })
            })
            .collect();
        let mut history = ResampleHistory::default();
        let mut consumed_total = 0;
        let mut phase = 0.37;
        let mut actual = Vec::with_capacity(511 * channels);
        let mut expected = Vec::with_capacity(511 * channels);
        for (block, source_rate) in [
            (1, 48_000),
            (7, 44_100),
            (64, 96_000),
            (127, 192_000),
            (511, 763_200),
            (13, 768_000),
            (1, 384_000),
            (127, 8_000),
            (64, 48_000),
            (511, 44_100),
        ] {
            convert_source_format_into(
                &input,
                ResampleSpec {
                    mix_matrix: None,
                    render_samples: true,
                    history: &[],
                    input_channels: channels,
                    source_rate: f64::from(source_rate).into(),
                    output_rate: 48_000,
                    source_phase: consumed_total as f64 + phase,
                    output_channels: channels,
                    max_output_frames: block,
                },
                &mut expected,
                &mut scratch,
            );
            let count = streaming_input_frames(block, phase, f64::from(source_rate), 48_000);
            let chunk = &input[consumed_total * channels..(consumed_total + count) * channels];
            convert_source_format_into(
                chunk,
                ResampleSpec {
                    mix_matrix: None,
                    render_samples: true,
                    history: history.samples(),
                    input_channels: channels,
                    source_rate: f64::from(source_rate).into(),
                    output_rate: 48_000,
                    source_phase: phase,
                    output_channels: channels,
                    max_output_frames: block,
                },
                &mut actual,
                &mut scratch,
            );
            assert_eq!(actual.len(), block * channels);
            for (sample, reference) in actual.iter().zip(&expected) {
                assert!(
                    (sample - reference).abs() < 3e-5,
                    "history discontinuity: channels={channels} rate={source_rate} frames={block} sample={sample} reference={reference}"
                );
            }
            let next = snap_source_frame(phase + block as f64 * source_rate as f64 / 48_000.0);
            let consumed = next.floor() as usize;
            history.advance(chunk, consumed, channels);
            consumed_total += consumed;
            phase = next - consumed as f64;
        }
    }
}

#[test]
fn per_frame_rates_match_single_sample_conversion_across_filter_boundaries() {
    let rates: Vec<_> = [0.0625, 0.9, 1.0, 1.001, 3.99, 4.01, 7.99, 8.01, 16.0, 24.0]
        .into_iter()
        .cycle()
        .take(257)
        .map(|ratio| ratio * 44_100.0)
        .collect();
    for channels in [1, 2, 6, 8] {
        let input: Vec<_> = (0..4096 * channels)
            .map(|sample| (sample as f32 * 0.037).sin())
            .collect();
        let mut expected = Vec::new();
        let mut history = ResampleHistory::default();
        let mut scratch = ResampleScratch::default();
        let mut sample = Vec::with_capacity(channels);
        let mut consumed = 0;
        let mut phase = 0.37;
        for &rate in &rates {
            let end = convert_source_format_into(
                &input[consumed * channels..],
                ResampleSpec {
                    mix_matrix: None,
                    render_samples: true,
                    history: history.samples(),
                    input_channels: channels,
                    source_rate: rate.into(),
                    output_rate: 48_000,
                    source_phase: phase,
                    output_channels: channels,
                    max_output_frames: 1,
                },
                &mut sample,
                &mut scratch,
            );
            expected.extend_from_slice(&sample);
            let advance = end.floor() as usize;
            history.advance(&input[consumed * channels..], advance, channels);
            consumed += advance;
            phase = end - advance as f64;
        }
        let mut actual = Vec::with_capacity(rates.len() * channels);
        let end = convert_source_format_into(
            &input,
            ResampleSpec {
                mix_matrix: None,
                render_samples: true,
                history: &[],
                input_channels: channels,
                source_rate: SourceRates::PerFrame(&rates),
                output_rate: 48_000,
                source_phase: 0.37,
                output_channels: channels,
                max_output_frames: rates.len(),
            },
            &mut actual,
            &mut scratch,
        );
        assert_eq!(actual.len(), expected.len());
        assert!((end - (consumed as f64 + phase)).abs() < 1e-9);
        for (actual, expected) in actual.iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 3e-6,
                "channels={channels}: {actual} vs {expected}"
            );
        }
    }
}

#[test]
fn variable_rate_conversion_stops_at_source_end_and_handles_empty_rates() {
    let mut scratch = ResampleScratch::default();
    let mut output = Vec::with_capacity(8);
    for rates in [&[][..], &[48_000.0, 96_000.0, 24_000.0, 48_000.0][..]] {
        let end = convert_source_format_into(
            &[0.25, 0.5],
            ResampleSpec {
                mix_matrix: None,
                render_samples: true,
                history: &[],
                input_channels: 1,
                source_rate: SourceRates::PerFrame(rates),
                output_rate: 48_000,
                source_phase: 0.0,
                output_channels: 1,
                max_output_frames: 8,
            },
            &mut output,
            &mut scratch,
        );
        if rates.is_empty() {
            assert!(output.is_empty());
            assert_eq!(end, 0.0);
        } else {
            assert_eq!(output.len(), 2);
            assert_eq!(end, 3.0);
        }
    }
}
