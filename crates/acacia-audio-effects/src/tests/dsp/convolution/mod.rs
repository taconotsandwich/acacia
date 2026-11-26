use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestRunner};

use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

mod memory;
mod numerical;
mod storage;

const SAMPLE_RATE: u32 = 48_000;
const TOLERANCE: f32 = 1e-4;

fn wet(effect: &mut ConvolutionReverb) {
    assert!(effect.set_param(ConvolutionReverb::MIX, (1.0).into()));
    assert!(effect.set_param(ConvolutionReverb::GAIN_DB, (0.0).into()));
}

fn direct_convolution(
    input: &[f32],
    impulse_response: &[f32],
    channels: usize,
    ir_channels: usize,
) -> Vec<f32> {
    let input_frames = input.len() / channels;
    let ir_frames = impulse_response.len() / ir_channels;
    let mut output = vec![0.0_f64; (input_frames + ir_frames - 1) * channels];
    for input_frame in 0..input_frames {
        for ir_frame in 0..ir_frames {
            for channel in 0..channels {
                let ir_channel = if ir_channels == 1 { 0 } else { channel };
                output[(input_frame + ir_frame) * channels + channel] +=
                    f64::from(input[input_frame * channels + channel])
                        * f64::from(impulse_response[ir_frame * ir_channels + ir_channel]);
            }
        }
    }
    output.into_iter().map(|sample| sample as f32).collect()
}

fn process_in_chunks(
    effect: &mut ConvolutionReverb,
    samples: &mut [f32],
    channels: usize,
    chunk_pattern: &[usize],
) {
    let total_frames = samples.len() / channels;
    let mut frame_offset = 0;
    let mut chunk_index = 0;
    while frame_offset < total_frames {
        let frames =
            chunk_pattern[chunk_index % chunk_pattern.len()].min(total_frames - frame_offset);
        let first = frame_offset * channels;
        let last = (frame_offset + frames) * channels;
        effect.process(
            &mut samples[first..last],
            frames,
            channels,
            SAMPLE_RATE,
            None,
        );
        frame_offset += frames;
        chunk_index += 1;
    }
}

fn assert_close(actual: &[f32], expected: &[f32]) -> Result<(), TestCaseError> {
    prop_assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        let difference = (*actual - *expected).abs();
        prop_assert!(
            difference <= TOLERANCE,
            "sample {index}: actual {actual}, expected {expected}, difference {difference}"
        );
    }
    Ok(())
}

#[test]
fn partitioned_convolution_matches_direct_convolution_for_seeded_random_data() {
    let strategy = (vec(-1.0f32..1.0, 300), vec(-1.0f32..1.0, 4_096));
    let config = Config {
        cases: 4,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(0xaca_c1ab_2000_0001),
        ..Config::default()
    };
    let mut runner = TestRunner::new(config);

    runner
        .run(&strategy, |(impulse_response, input)| {
            let expected = direct_convolution(&input, &impulse_response, 1, 1);
            let mut actual = input;
            actual.resize(expected.len(), 0.0);
            let mut effect =
                ConvolutionReverb::new(128, 1, &acacia_audio_core::AudioMemory::default()).unwrap();
            wet(&mut effect);
            effect.set_impulse_response(&impulse_response, 1).unwrap();
            process_in_chunks(&mut effect, &mut actual, 1, &[128]);
            assert_close(&actual, &expected)
        })
        .unwrap();
}

#[test]
fn partial_partitions_and_irregular_callbacks_remain_sample_aligned() {
    let impulse_response = (0..300)
        .map(|index| ((index * 47 % 101) as f32 - 50.0) / 100.0)
        .collect::<Vec<_>>();
    let input = (0..777)
        .map(|index| ((index * 29 % 89) as f32 - 44.0) / 80.0)
        .collect::<Vec<_>>();
    let expected = direct_convolution(&input, &impulse_response, 1, 1);
    let mut actual = input;
    actual.resize(expected.len(), 0.0);
    let mut effect =
        ConvolutionReverb::new(96, 1, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert_eq!(effect.partition_size, 128);
    wet(&mut effect);
    effect.set_impulse_response(&impulse_response, 1).unwrap();

    process_in_chunks(&mut effect, &mut actual, 1, &[17, 31, 79, 1, 96, 7]);
    assert_close(&actual, &expected).unwrap();
}

#[test]
fn mono_and_stereo_impulse_responses_map_channels_independently() {
    let input = [1.0, 0.0, 0.0, 2.0, 0.0, 0.0];

    let mut mono =
        ConvolutionReverb::new(3, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    wet(&mut mono);
    mono.set_impulse_response(&[1.0, 0.5], 1).unwrap();
    let mut mono_output = input.to_vec();
    mono_output.resize(8, 0.0);
    process_in_chunks(&mut mono, &mut mono_output, 2, &[1, 2]);
    assert_close(&mono_output, &[1.0, 0.0, 0.5, 2.0, 0.0, 1.0, 0.0, 0.0]).unwrap();

    let mut stereo =
        ConvolutionReverb::new(3, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    wet(&mut stereo);
    stereo
        .set_impulse_response(&[1.0, 0.25, 0.5, -0.5], 2)
        .unwrap();
    let mut stereo_output = input.to_vec();
    stereo_output.resize(8, 0.0);
    process_in_chunks(&mut stereo, &mut stereo_output, 2, &[2, 1]);
    assert_close(&stereo_output, &[1.0, 0.0, 0.5, 0.5, 0.0, -1.0, 0.0, 0.0]).unwrap();
    assert_eq!(stereo.tail_samples(), 2);
}

#[test]
fn process_is_allocation_free_for_full_and_partial_blocks() {
    for (channels, ir_channels) in [(1, 1), (2, 1), (2, 2)] {
        let mut effect =
            ConvolutionReverb::new(128, channels, &acacia_audio_core::AudioMemory::default())
                .unwrap();
        wet(&mut effect);
        effect
            .set_impulse_response(&vec![0.25; 300 * ir_channels], ir_channels)
            .unwrap();
        let mut samples = vec![0.5; 1_537 * channels];

        let operations = measure_memory_operations(|| {
            process_in_chunks(&mut effect, &mut samples, channels, &[128, 33, 1, 511, 7]);
            effect.reset();
            process_in_chunks(&mut effect, &mut samples, channels, &[17, 129, 64]);
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
    }
}

#[test]
fn empty_effect_is_pass_through_and_valid_ir_tail_is_its_frame_length() {
    let mut effect =
        ConvolutionReverb::new(64, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    wet(&mut effect);
    let mut samples = [0.25, -0.5, 0.75, -1.0];
    effect.process(&mut samples, 2, 2, SAMPLE_RATE, None);
    assert_eq!(samples, [0.25, -0.5, 0.75, -1.0]);
    assert_eq!(effect.tail_samples(), 0);

    effect.set_impulse_response(&[0.0; 600], 2).unwrap();
    assert_eq!(effect.tail_samples(), 300);
}

#[test]
fn loaded_effect_flushes_non_finite_input_and_reports_its_kind() {
    let mut effect =
        ConvolutionReverb::new(64, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.set_impulse_response(&[1.0], 1).unwrap();
    let mut samples = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.5];
    effect.process(&mut samples, 2, 2, SAMPLE_RATE, None);
    assert!(samples.iter().all(|sample| sample.is_finite()));
    assert_eq!(effect.kind(), DspEffectKind::ConvolutionReverb);
    assert_eq!(effect.name(), effect.kind().name());
}

#[test]
fn parameter_table_clamps_values_and_rejects_unknown_indices() {
    let mut effect =
        ConvolutionReverb::new(64, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    for (index, param) in ConvolutionReverb::PARAMS.iter().enumerate() {
        assert!(effect.set_param(index, (f32::INFINITY).into()));
        assert_eq!(
            effect.param(index).and_then(|value| value.float()),
            Some(param.float_bounds().unwrap().1)
        );
        assert!(effect.set_param(index, (f32::NEG_INFINITY).into()));
        assert_eq!(
            effect.param(index).and_then(|value| value.float()),
            Some(param.float_bounds().unwrap().0)
        );
        assert!(effect.set_param(index, (f32::NAN).into()));
        assert_eq!(
            effect.param(index).and_then(|value| value.float()),
            Some(param.float_bounds().unwrap().2)
        );
    }
    assert!(!effect.set_param(ConvolutionReverb::PARAMS.len(), (1.0).into()));
}

#[test]
fn invalid_impulse_response_does_not_replace_the_loaded_one() {
    let mut effect =
        ConvolutionReverb::new(64, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.set_impulse_response(&[1.0, 0.5], 1).unwrap();
    assert!(effect.set_impulse_response(&[], 1).is_err());
    assert!(effect.set_impulse_response(&[1.0], 3).is_err());
    assert!(effect.set_impulse_response(&[1.0, 0.0, 0.5], 2).is_err());
    for sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(effect.set_impulse_response(&[sample, 0.0], 1).is_err());
    }
    let too_long = vec![0.0; 64 * (MAX_IR_PARTITIONS + 1)];
    assert!(effect.set_impulse_response(&too_long, 1).is_err());
    assert_eq!(effect.tail_samples(), 2);
}

#[test]
fn stereo_ir_is_rejected_for_a_mono_effect() {
    let mut effect =
        ConvolutionReverb::new(64, 1, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(effect.set_impulse_response(&[1.0, 1.0], 2).is_err());
}
