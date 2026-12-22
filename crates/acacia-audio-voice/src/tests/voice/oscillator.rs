use super::*;
use std::f64::consts::{PI, TAU};

#[test]
fn a_sine_advances_its_phase_by_frequency_over_the_mixer_rate() {
    for (frequency, playback_rate) in [(12_000.0, 1.0), (6_000.0, 2.0)] {
        let mut sine = Oscillator::new(AudioOscillatorOptions {
            waveform: AudioWaveform::Sine,
            frequency,
            ..Default::default()
        });
        let samples: Vec<f32> = (0..8).map(|_| sine.sample(48_000, playback_rate)).collect();
        assert_eq!([samples[0], samples[1], samples[3]], [0.0, 0.5, -0.5]);
        assert!(samples[2].abs() < 1e-6, "{samples:?}");
        assert_eq!(samples[..4], samples[4..]);
    }
}

#[test]
fn band_limited_tables_follow_the_naive_shapes_at_low_pitch() {
    let tables = tables::BandlimitedTables::shared();
    let naive = |waveform, phase: f64| match waveform {
        AudioWaveform::Sawtooth => 2.0 * phase - 1.0,
        AudioWaveform::Square => {
            if phase < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        _ => 1.0 - 4.0 * (phase - 0.5).abs(),
    };
    for waveform in [AudioWaveform::Sawtooth, AudioWaveform::Square, AudioWaveform::Triangle] {
        for phase in [0.125, 0.25, 0.3, 0.375, 0.625, 0.7, 0.75, 0.875] {
            for step in [1e-6, 1e-4] {
                let value = tables.sample(waveform, phase, step);
                let expected = naive(waveform, phase);
                assert!(
                    (value - expected).abs() < 0.01,
                    "{waveform:?} at {phase}, step {step}: {value} against {expected}"
                );
            }
        }
    }
}

#[test]
fn near_nyquist_only_the_fundamental_remains_between_table_frames() {
    let tables = tables::BandlimitedTables::shared();
    for phase in [0.1, 0.3, 0.45, 0.8] {
        let fundamental = (TAU * phase).sin();
        for (waveform, gain) in [(AudioWaveform::Sawtooth, -2.0 / PI), (AudioWaveform::Square, 4.0 / PI)] {
            let value = tables.sample(waveform, phase, 0.4);
            assert!(
                (value - gain * fundamental).abs() < 1e-6,
                "{waveform:?} at {phase}: {value}"
            );
        }
        let triangle = tables.sample(AudioWaveform::Triangle, phase, 0.4);
        assert!(
            (triangle + 8.0 / (PI * PI) * (TAU * phase).cos()).abs() < 1e-6,
            "{phase}: {triangle}"
        );
    }
}
