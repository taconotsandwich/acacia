use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const RATE: u32 = 48_000;

/// A stereo second of a 1 kHz sine at `peak`.
fn tone(peak: f32) -> Vec<f32> {
    (0..RATE as usize)
        .flat_map(|frame| {
            let value = peak * (std::f32::consts::TAU * 1000.0 * frame as f32 / RATE as f32).sin();
            [value, value]
        })
        .collect()
}

fn peak_of(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak, sample| peak.max(sample.abs()))
}

fn normalize(fade_ms: f32, threshold: f32) -> Normalize {
    let mut effect = Normalize::new(RATE);
    assert!(effect.set_param(Normalize::FADE_MS, fade_ms.into()));
    assert!(effect.set_param(Normalize::THRESHOLD, threshold.into()));
    effect
}

#[test]
fn quiet_input_rises_to_full_scale_over_the_fade_without_allocating() {
    let mut effect = normalize(50.0, 0.01);
    let mut samples = tone(0.25);
    let operations = measure_memory_operations(|| {
        for chunk in samples.chunks_mut(256) {
            effect.process(chunk, chunk.len() / 2, 2, RATE, None);
        }
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let settled = peak_of(&samples[samples.len() - 9_600..]);
    assert!((settled - 1.0).abs() < 0.01, "settled at {settled}");
    assert!(peak_of(&samples) <= 1.0 + 1e-6, "never past full scale");
}

#[test]
fn the_gain_stops_at_its_maximum() {
    let mut effect = normalize(50.0, 0.001);
    assert!(effect.set_param(Normalize::MAX_GAIN, (20.0).into()));
    let mut samples = tone(0.01);
    effect.process(&mut samples, RATE as usize, 2, RATE, None);
    let settled = peak_of(&samples[samples.len() - 9_600..]);
    assert!((settled - 0.2).abs() < 0.002, "settled at {settled}");
}

#[test]
fn input_under_the_threshold_keeps_the_gain() {
    let mut effect = normalize(50.0, 0.1);
    let mut samples = tone(0.01);
    effect.process(&mut samples, RATE as usize, 2, RATE, None);
    let settled = peak_of(&samples[samples.len() - 9_600..]);
    assert!((settled - 0.01).abs() < 1e-4, "noise stayed at {settled}");
}

#[test]
fn a_louder_passage_pulls_the_gain_down_at_once() {
    let mut effect = normalize(500.0, 0.01);
    let mut quiet = tone(0.05);
    effect.process(&mut quiet, RATE as usize, 2, RATE, None);
    assert!(peak_of(&quiet[quiet.len() - 9_600..]) > 0.99);
    let mut loud = tone(0.5);
    effect.process(&mut loud, RATE as usize, 2, RATE, None);
    assert!(
        peak_of(&loud) <= 1.0 + 1e-6,
        "clipped at {}",
        peak_of(&loud)
    );
    let settled = peak_of(&loud[loud.len() - 9_600..]);
    assert!((settled - 1.0).abs() < 0.01, "settled at {settled}");
    effect.reset();
    let mut again = tone(0.5);
    effect.process(&mut again, RATE as usize, 2, RATE, None);
    let first = peak_of(&again[..96]);
    assert!(
        (first - 0.5).abs() < 0.02,
        "a reset starts from unity: {first}"
    );
    let settled = peak_of(&again[again.len() - 9_600..]);
    assert!((settled - 1.0).abs() < 0.01, "and rises again: {settled}");
}
