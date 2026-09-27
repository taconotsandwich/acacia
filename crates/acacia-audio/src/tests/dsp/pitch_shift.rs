use super::*;
use crate::test_allocation::measure_memory_operations;

#[test]
fn octave_shifts_keep_duration_and_change_frequency_without_callback_allocations() {
    for semitones in [-24.0, -12.0, 12.0, 24.0] {
        let mut effect = PitchShift::new(1);
        effect.set_param(PitchShift::SEMITONES, semitones.into());
        let mut samples: Vec<_> = (0..48_000)
            .map(|frame| (std::f32::consts::TAU * 440.0 * frame as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let operations = measure_memory_operations(|| {
            for chunk in samples.chunks_mut(128) {
                effect.process(chunk, chunk.len(), 1, 48_000);
            }
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        let tail = &samples[8_000..];
        let crossings = tail
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        let frequency = crossings as f32 * 48_000.0 / tail.len() as f32;
        let expected = 440.0 * 2f32.powf(semitones / 12.0);
        assert!(
            (frequency - expected).abs() / expected < 0.05,
            "{semitones}: {frequency} Hz"
        );
    }
}

#[test]
fn unity_pitch_preserves_the_waveform_after_its_declared_latency() {
    let mut effect = PitchShift::new(1);
    let input: Vec<_> = (0..8_000)
        .map(|frame| (frame as f32 * 0.13).sin())
        .collect();
    let mut actual = input.clone();
    effect.process(&mut actual, 8_000, 1, 48_000);
    let latency = effect.latency_frames();
    for (actual, expected) in actual[latency..].iter().zip(&input) {
        assert!((actual - expected).abs() < 1e-4);
    }
}
