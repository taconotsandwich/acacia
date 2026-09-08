use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestRunner};

use super::*;
use crate::test_allocation::measure_memory_operations;

const SAMPLE_RATE: u32 = 48_000;
const TOLERANCE: f32 = 1e-4;

fn wet(effect: &mut ConvolutionReverb) {
    assert!(effect.set_param(ConvolutionReverb::MIX, 1.0));
    assert!(effect.set_param(ConvolutionReverb::GAIN_DB, 0.0));
}

fn direct_convolution(input: &[f32], impulse_response: &[f32]) -> Vec<f32> {
    let mut output = vec![0.0; input.len() + impulse_response.len() - 1];
    for (input_index, input_sample) in input.iter().copied().enumerate() {
        for (ir_index, ir_sample) in impulse_response.iter().copied().enumerate() {
            output[input_index + ir_index] += input_sample * ir_sample;
        }
    }
    output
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
        effect.process(&mut samples[first..last], frames, channels, SAMPLE_RATE);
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
            let expected = direct_convolution(&input, &impulse_response);
            let mut actual = input;
            actual.resize(expected.len(), 0.0);
            let mut effect = ConvolutionReverb::new(128, 1);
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
    let expected = direct_convolution(&input, &impulse_response);
    let mut actual = input;
    actual.resize(expected.len(), 0.0);
    let mut effect = ConvolutionReverb::new(96, 1);
    assert_eq!(effect.partition_size, 128);
    wet(&mut effect);
    effect.set_impulse_response(&impulse_response, 1).unwrap();

    process_in_chunks(&mut effect, &mut actual, 1, &[17, 31, 79, 1, 96, 7]);
    assert_close(&actual, &expected).unwrap();
}

#[test]
fn mono_and_stereo_impulse_responses_map_channels_independently() {
    let input = [1.0, 0.0, 0.0, 2.0, 0.0, 0.0];

    let mut mono = ConvolutionReverb::new(3, 2);
    wet(&mut mono);
    mono.set_impulse_response(&[1.0, 0.5], 1).unwrap();
    let mut mono_output = input.to_vec();
    mono_output.resize(8, 0.0);
    process_in_chunks(&mut mono, &mut mono_output, 2, &[1, 2]);
    assert_close(&mono_output, &[1.0, 0.0, 0.5, 2.0, 0.0, 1.0, 0.0, 0.0]).unwrap();

    let mut stereo = ConvolutionReverb::new(3, 2);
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
    let mut effect = ConvolutionReverb::new(128, 2);
    wet(&mut effect);
    effect.set_impulse_response(&[0.25; 300], 1).unwrap();
    let mut full_block = [0.5; 256];
    let mut partial_block = [0.25; 66];

    let operations = measure_memory_operations(|| {
        effect.process(&mut full_block, 128, 2, SAMPLE_RATE);
        effect.process(&mut partial_block, 33, 2, SAMPLE_RATE);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn empty_effect_is_pass_through_and_valid_ir_tail_is_its_frame_length() {
    let mut effect = ConvolutionReverb::new(64, 2);
    wet(&mut effect);
    let mut samples = [0.25, -0.5, 0.75, -1.0];
    effect.process(&mut samples, 2, 2, SAMPLE_RATE);
    assert_eq!(samples, [0.25, -0.5, 0.75, -1.0]);
    assert_eq!(effect.tail_samples(), 0);

    effect.set_impulse_response(&[0.0; 600], 2).unwrap();
    assert_eq!(effect.tail_samples(), 300);
}

#[test]
fn loaded_effect_flushes_non_finite_input_and_reports_its_kind() {
    let mut effect = ConvolutionReverb::new(64, 2);
    effect.set_impulse_response(&[1.0], 1).unwrap();
    let mut samples = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.5];
    effect.process(&mut samples, 2, 2, SAMPLE_RATE);
    assert!(samples.iter().all(|sample| sample.is_finite()));
    assert_eq!(effect.kind(), DspEffectKind::ConvolutionReverb);
    assert_eq!(effect.name(), effect.kind().name());
}

#[test]
fn parameter_table_clamps_values_and_rejects_unknown_indices() {
    let mut effect = ConvolutionReverb::new(64, 2);
    for (index, param) in ConvolutionReverb::PARAMS.iter().copied().enumerate() {
        assert!(effect.set_param(index, f32::INFINITY));
        assert_eq!(effect.param(index), Some(param.max));
        assert!(effect.set_param(index, f32::NEG_INFINITY));
        assert_eq!(effect.param(index), Some(param.min));
        assert!(effect.set_param(index, f32::NAN));
        assert_eq!(effect.param(index), Some(param.default));
    }
    assert!(!effect.set_param(ConvolutionReverb::PARAMS.len(), 1.0));
}

#[test]
fn invalid_impulse_response_does_not_replace_the_loaded_one() {
    let mut effect = ConvolutionReverb::new(64, 2);
    effect.set_impulse_response(&[1.0, 0.5], 1).unwrap();
    assert!(effect.set_impulse_response(&[], 1).is_err());
    assert!(effect.set_impulse_response(&[1.0], 3).is_err());
    assert!(effect.set_impulse_response(&[1.0, 0.0, 0.5], 2).is_err());
    assert!(effect.set_impulse_response(&[f32::NAN, 0.0], 1).is_err());
    let too_long = vec![0.0; 64 * (MAX_IR_PARTITIONS + 1)];
    assert!(effect.set_impulse_response(&too_long, 1).is_err());
    assert_eq!(effect.tail_samples(), 2);
}

#[test]
fn stereo_ir_is_rejected_for_a_mono_effect() {
    let mut effect = ConvolutionReverb::new(64, 1);
    assert!(effect.set_impulse_response(&[1.0, 1.0], 2).is_err());
}
