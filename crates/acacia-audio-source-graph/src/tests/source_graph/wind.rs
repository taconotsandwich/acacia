use super::*;

const RATE: u32 = 48_000;

/// Two seconds at fixed pins, less the first tenth while the band settles.
fn steady(options: WindOptions) -> Vec<f64> {
    let mut wind = Wind::new(options, RATE);
    let mut samples: Vec<f64> = (0..2 * RATE)
        .map(|_| f64::from(wind.sample(options.speed, options.intensity, 1.0, false)))
        .collect();
    samples.split_off(RATE as usize / 10)
}

fn mean(samples: &[f64]) -> f64 {
    samples.iter().sum::<f64>() / samples.len() as f64
}

fn correlation(samples: &[f64], lag: usize) -> f64 {
    let product: f64 = samples.iter().zip(&samples[lag..]).map(|(a, b)| a * b).sum();
    product / samples.iter().map(|value| value * value).sum::<f64>()
}

/// Half a period of the band's centre at speed 0.5: the geometric mean of
/// 200 and 4000 Hz, in samples.
fn half_period() -> usize {
    (f64::from(RATE) / (200.0_f64 * 4000.0).sqrt() * 0.5).round() as usize
}

fn narrow(turbulence: f32) -> Vec<f64> {
    steady(WindOptions {
        q: 20.0,
        turbulence,
        ..WindOptions::default()
    })
}

#[test]
fn default_options_are_valid_and_each_bad_field_is_named() {
    let base = WindOptions::default();
    assert_eq!(base.problem(), None);
    for (options, field) in [
        (WindOptions { speed: 1.5, ..base }, "speed"),
        (
            WindOptions {
                intensity: -0.1,
                ..base
            },
            "intensity",
        ),
        (WindOptions { low_hz: 0.0, ..base }, "low_hz"),
        (WindOptions { high_hz: 100.0, ..base }, "high_hz"),
        (WindOptions { q: 0.05, ..base }, "q"),
        (
            WindOptions {
                turbulence: 2.0,
                ..base
            },
            "turbulence",
        ),
    ] {
        assert_eq!(options.problem().map(|(name, _)| name), Some(field));
    }
}

#[test]
fn output_is_centred_on_zero_at_the_level_speed_and_intensity_set() {
    for (speed, intensity) in [(0.0, 1.0), (0.5, 1.0), (1.0, 0.5)] {
        let samples = steady(WindOptions {
            speed,
            intensity,
            ..WindOptions::default()
        });
        let level = f64::from(intensity) * FULL_LEVEL * (STILL_LEVEL + (1.0 - STILL_LEVEL) * f64::from(speed));
        assert!(mean(&samples).abs() < 0.1 * level, "mean {}", mean(&samples));
        let rms = mean(&samples.iter().map(|value| value * value).collect::<Vec<_>>()).sqrt();
        assert!((rms / level - 1.0).abs() < 0.15, "rms {rms} for level {level}");
    }
}

#[test]
fn a_high_q_narrows_the_band_to_ring_at_its_centre() {
    let ringing = correlation(&narrow(0.0), half_period());
    assert!(ringing < -0.8, "{ringing}");
}

#[test]
fn turbulence_wanders_the_band_both_ways_around_its_centre() {
    // Wander that only ever rose would sit an octave up, where half a period
    // of the centre is a whole period and the band swings back in phase.
    let wandering = correlation(&narrow(1.0), half_period());
    assert!(wandering < -0.3, "{wandering}");
}
