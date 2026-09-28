use super::*;
use crate::test_allocation::measure_memory_operations;

fn render(tempo: f64, pitch: f64, channels: usize) -> Vec<f32> {
    let mut processor = TimePitchProcessor::new(channels, 48_000);
    let mut output = Vec::with_capacity(200_000 * channels);
    let mut frame = [0.0; crate::dsp::MAX_CHANNELS];
    for position in 0..48_000 + WINDOW {
        let value = (std::f32::consts::TAU * 440.0 * position as f32 / 48_000.0).sin() * 0.5;
        let input = [value; crate::dsp::MAX_CHANNELS];
        assert!(processor.push(&input[..channels], tempo, pitch));
        while processor.pop(&mut frame[..channels]) {
            output.extend_from_slice(&frame[..channels]);
        }
    }
    output
}

#[test]
fn tempo_and_transposition_change_duration_and_frequency_independently() {
    for tempo in [0.25, 0.7, 1.0, 1.3, 4.0] {
        for pitch in [0.25, 1.0, 4.0] {
            let output = render(tempo, pitch, 1);
            let expected_frames = 48_064.0 / tempo;
            let pending = MAX_FILTER_LOOKAHEAD as f64 / pitch + HOP as f64 / tempo;
            assert!(
                (output.len() as f64 - expected_frames).abs() <= pending + 2.0,
                "tempo={tempo} pitch={pitch} length={}",
                output.len()
            );
            let clean = &output[4096..];
            assert!(clean.iter().all(|sample| sample.is_finite()));
            let crossings = clean
                .windows(2)
                .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
                .count();
            let frequency = crossings as f64 * 48_000.0 / clean.len() as f64;
            let expected = 440.0 * pitch;
            assert!(
                (frequency - expected).abs() / expected < 0.03,
                "tempo={tempo} pitch={pitch} frequency={frequency}"
            );
        }
    }
}

#[test]
fn centered_stereo_stays_centered() {
    let output = render(0.7, 1.3, 2);
    assert!(
        output
            .as_chunks::<2>()
            .0
            .iter()
            .all(|pair| (pair[0] - pair[1]).abs() < 1e-6)
    );
}

#[test]
fn changing_rates_and_reset_keep_the_callback_allocation_free() {
    let mut processor = TimePitchProcessor::new(2, 48_000);
    let mut output = [0.0; 2];
    let operations = measure_memory_operations(|| {
        for index in 0..100_000 {
            if index % 20_000 == 0 {
                processor.reset();
            }
            let tempo = [0.25, 0.7, 1.3, 4.0][index / HOP % 4];
            let pitch = [4.0, 0.25, 1.7, 0.7][index / HOP % 4];
            let sample = (index as f32 * 0.137).sin();
            assert!(processor.push(&[sample, sample * 0.3], tempo, pitch));
            while processor.pop(&mut output) {
                assert!(output.iter().all(|sample| sample.is_finite()));
            }
        }
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn live_transposition_changes_keep_one_output_frame_per_input_after_priming() {
    let mut processor = TimePitchProcessor::new(1, 48_000);
    let mut output = [0.0];
    for index in 0..160_000 {
        let pitch = [0.25, 4.0, 0.31, 3.9, 1.0, 1.7][index / 79 % 6];
        assert!(processor.push(&[(index as f32 * 0.17).sin()], 1.0, pitch));
        if index >= TimePitchProcessor::pitch_latency() {
            assert!(
                processor.pop(&mut output),
                "output starvation at frame {index}"
            );
        }
    }
}

#[test]
fn full_output_applies_backpressure_without_growing_or_losing_input() {
    let mut processor = TimePitchProcessor::new(1, 48_000);
    let mut consumed = 0;
    let operations = measure_memory_operations(|| {
        while processor.push(&[0.2], 0.25, 4.0) {
            consumed += 1;
            assert!(consumed < 20_000);
        }
        let filled = processor.filled;
        assert!(!processor.push(&[0.3], 0.25, 4.0));
        assert_eq!(processor.filled, filled);
        while processor.pop(&mut [0.0]) {}
        assert!(processor.push(&[0.3], 0.25, 4.0));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}
