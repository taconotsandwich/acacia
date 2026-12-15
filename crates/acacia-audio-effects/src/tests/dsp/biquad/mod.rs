use std::f32::consts::TAU;

use super::*;

const SAMPLE_RATE: u32 = 48_000;
const FRAMES: usize = 48_000;

fn sine(frequency: f32) -> Vec<f32> {
    (0..FRAMES)
        .map(|frame| (TAU * frequency * frame as f32 / SAMPLE_RATE as f32).sin())
        .collect()
}

fn rms(samples: &[f32]) -> f32 {
    let square_sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    (square_sum / samples.len() as f32).sqrt()
}

fn response_db(effect: &mut dyn AudioEffectProcessor, frequency: f32) -> f32 {
    let input = sine(frequency);
    let mut output = input.clone();
    effect.process(&mut output, FRAMES, 1, SAMPLE_RATE, None);
    let settled = FRAMES / 2;
    20.0 * (rms(&output[settled..]) / rms(&input[settled..])).log10()
}

#[test]
fn low_pass_is_minus_three_db_at_cutoff() {
    let mut effect = LowPass::new(SAMPLE_RATE);
    assert!(effect.set_param(LowPass::CUTOFF, (1000.0).into()));
    let db = response_db(&mut effect, 1000.0);
    assert!((db + 3.0103).abs() <= 0.3, "measured {db} dB");
}

#[test]
fn high_pass_leaves_ten_khz_unchanged() {
    let mut effect = HighPass::new(SAMPLE_RATE);
    assert!(effect.set_param(HighPass::CUTOFF, (100.0).into()));
    let db = response_db(&mut effect, 10_000.0);
    assert!(db.abs() <= 0.1, "measured {db} dB");
}

#[test]
fn notch_removes_its_cutoff_and_passes_distant_tones() {
    let mut effect = Notch::new(SAMPLE_RATE);
    assert!(effect.set_param(Notch::CUTOFF, (1000.0).into()));
    let db = response_db(&mut effect, 1000.0);
    assert!(db < -40.0, "measured {db} dB at the cutoff");
    for frequency in [100.0, 10_000.0] {
        effect.reset();
        let db = response_db(&mut effect, frequency);
        assert!(db.abs() <= 0.2, "measured {db} dB at {frequency} Hz");
    }
}

#[test]
fn high_shelf_lifts_the_top_and_leaves_the_bottom_unchanged() {
    let mut effect = HighShelf::new(SAMPLE_RATE);
    assert!(effect.set_param(HighShelf::GAIN_DB, (6.0).into()));
    let db = response_db(&mut effect, 100.0);
    assert!(db.abs() <= 0.1, "measured {db} dB at 100 Hz");
    effect.reset();
    let db = response_db(&mut effect, 20_000.0);
    assert!((db - 6.0).abs() <= 0.3, "measured {db} dB at 20 kHz");
}

#[test]
fn low_shelf_lifts_the_bottom_and_leaves_the_top_unchanged() {
    let mut effect = LowShelf::new(SAMPLE_RATE);
    assert!(effect.set_param(LowShelf::GAIN_DB, (6.0).into()));
    let db = response_db(&mut effect, 20.0);
    assert!((db - 6.0).abs() <= 0.3, "measured {db} dB at 20 Hz");
    effect.reset();
    let db = response_db(&mut effect, 10_000.0);
    assert!(db.abs() <= 0.1, "measured {db} dB at 10 kHz");
}

#[test]
fn peaking_adds_six_db_at_its_center() {
    let mut effect = Peaking::new(SAMPLE_RATE);
    assert!(effect.set_param(Peaking::CUTOFF, (2000.0).into()));
    assert!(effect.set_param(Peaking::GAIN_DB, (6.0).into()));
    let db = response_db(&mut effect, 2000.0);
    assert!((db - 6.0).abs() <= 0.3, "measured {db} dB");
}
