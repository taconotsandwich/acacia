use super::*;
use crate::AudioClipData;

const RATE: u32 = 48_000;

fn samples(clip: &AudioClip) -> &[f32] {
    match &clip.data {
        AudioClipData::Buffer(data) => data,
        other => panic!("a generated clip is buffered: {other:?}"),
    }
}

fn rising_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
        .count()
}

#[test]
fn a_sine_has_the_asked_frequency_and_peak() {
    let clip = AudioClip::generated(AudioWaveform::Sine, 440.0, 1.0, RATE);
    assert_eq!(clip.sample_rate, RATE);
    assert_eq!(clip.channels, 1);
    assert_eq!(clip.frames, u64::from(RATE));
    assert_eq!(clip.duration, 1.0);
    assert!(crate::engine::load_type_matches_data(&clip));
    let data = samples(&clip);
    assert_eq!(data.len(), RATE as usize);
    assert_eq!(rising_crossings(data), 440);
    let peak = data.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    assert!((peak - 0.5).abs() < 1e-3, "peak {peak}");
}

#[test]
fn the_other_shapes_cycle_at_the_frequency_inside_the_peak() {
    for waveform in [AudioWaveform::Square, AudioWaveform::Sawtooth, AudioWaveform::Triangle] {
        let clip = AudioClip::generated(waveform, 100.0, 1.0, RATE);
        let data = samples(&clip);
        let crossings = rising_crossings(data);
        assert!((99..=100).contains(&crossings), "{waveform:?}: {crossings} cycles");
        let (low, high) = data.iter().fold((0.0_f32, 0.0_f32), |(low, high), sample| {
            (low.min(*sample), high.max(*sample))
        });
        assert!(
            (low + 0.5).abs() < 1e-2 && (high - 0.5).abs() < 1e-2,
            "{waveform:?}: {low}..{high}"
        );
    }
    let square = AudioClip::generated(AudioWaveform::Square, 100.0, 0.01, RATE);
    assert!(samples(&square).iter().all(|sample| sample.abs() == 0.5));
}

#[test]
fn noise_fills_the_range_without_bias_and_repeats_exactly() {
    let clip = AudioClip::generated(AudioWaveform::Noise, 0.0, 1.0, RATE);
    let data = samples(&clip);
    assert!(data.iter().all(|sample| sample.abs() <= 0.5));
    let mean = data.iter().map(|sample| f64::from(*sample)).sum::<f64>() / data.len() as f64;
    assert!(mean.abs() < 0.01, "mean {mean}");
    assert!(data.iter().any(|sample| sample.abs() > 0.45));
    let again = AudioClip::generated(AudioWaveform::Noise, 0.0, 1.0, RATE);
    assert_eq!(samples(&again), data);
}

#[test]
fn degenerate_lengths_and_rates_make_an_empty_clip() {
    let empty = AudioClip::generated(AudioWaveform::Sine, 440.0, 0.0, RATE);
    assert_eq!(empty.frames, 0);
    assert!(samples(&empty).is_empty());
    let negative = AudioClip::generated(AudioWaveform::Sine, 440.0, -1.0, 0);
    assert_eq!(negative.frames, 0);
    assert_eq!(negative.sample_rate, 1);
}
