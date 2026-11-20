//! Measured responses of the grown bands, against closed-form filter and
//! dynamics curves rather than anything the effects compute themselves.
use super::*;

/// An RBJ peaking section's magnitude, independent of the effect's arithmetic.
fn peaking_db(frequency: f64, center: f64, q: f64, gain_db: f64, rate: f64) -> f64 {
    let amplitude = 10f64.powf(gain_db / 40.0);
    let w0 = std::f64::consts::TAU * center / rate;
    let alpha = w0.sin() / (2.0 * q);
    let b = [
        1.0 + alpha * amplitude,
        -2.0 * w0.cos(),
        1.0 - alpha * amplitude,
    ];
    let a = [
        1.0 + alpha / amplitude,
        -2.0 * w0.cos(),
        1.0 - alpha / amplitude,
    ];
    let w = std::f64::consts::TAU * frequency / rate;
    let magnitude = |c: [f64; 3]| {
        let real = c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos();
        let imaginary = -(c[1] * w.sin() + c[2] * (2.0 * w).sin());
        real.hypot(imaginary)
    };
    20.0 * (magnitude(b) / magnitude(a)).log10()
}

/// The level through the effect of a settled sine, by correlation over a whole
/// number of cycles. Frequencies are multiples of ten hertz.
fn measure_db(effect: &mut dyn DspEffect, frequency: f64, level: f64) -> f64 {
    const SETTLE: usize = RATE as usize / 2;
    const WINDOW: usize = RATE as usize / 10;
    effect.reset();
    let w = std::f64::consts::TAU * frequency / f64::from(RATE);
    let (mut real, mut imaginary) = (0.0f64, 0.0f64);
    let mut buffer = [0.0f32; MAX_FRAMES * 2];
    let mut frame = 0;
    while frame < SETTLE + WINDOW {
        let count = MAX_FRAMES.min(SETTLE + WINDOW - frame);
        for index in 0..count {
            let sample = (level * (w * (frame + index) as f64).sin()) as f32;
            buffer[index * 2] = sample;
            buffer[index * 2 + 1] = sample;
        }
        effect.process(&mut buffer[..count * 2], count, 2, RATE, None);
        for index in 0..count {
            let at = frame + index;
            if at >= SETTLE {
                real += f64::from(buffer[index * 2]) * (w * at as f64).cos();
                imaginary += f64::from(buffer[index * 2]) * (w * at as f64).sin();
            }
        }
        frame += count;
    }
    let amplitude = 2.0 * real.hypot(imaginary) / WINDOW as f64;
    20.0 * (amplitude / level).log10()
}

const EQ_BANDS: [(usize, f32, f32, f32); 6] = [
    (Eq::SUB_FREQUENCY, 60.0, 1.0, 9.0),
    (Eq::LOW_FREQUENCY, 200.0, 0.8, -7.0),
    (Eq::LOW_MID_FREQUENCY, 700.0, 2.0, 5.0),
    (Eq::HIGH_MID_FREQUENCY, 2500.0, 1.2, -11.0),
    (Eq::HIGH_FREQUENCY, 7000.0, 3.0, 8.0),
    (Eq::AIR_FREQUENCY, 16000.0, 0.9, 12.0),
];
const EQ_PROBES: [f64; 10] = [
    60.0, 130.0, 200.0, 420.0, 700.0, 1500.0, 2500.0, 7000.0, 11000.0, 16000.0,
];

#[test]
fn each_eq_band_matches_its_peaking_response_alone_and_together() {
    for (first, frequency, q, gain) in EQ_BANDS {
        let mut effect = Eq::new(RATE);
        effect.set_param(first, frequency.into());
        effect.set_param(first + 1, q.into());
        effect.set_param(first + 2, gain.into());
        for probe in EQ_PROBES {
            let measured = measure_db(&mut effect, probe, 0.25);
            let expected = peaking_db(
                probe,
                f64::from(frequency),
                f64::from(q),
                f64::from(gain),
                f64::from(RATE),
            );
            println!(
                "eq {first} {frequency} Hz probe {probe}: {measured:.3} dB, expected {expected:.3}"
            );
            assert!(
                (measured - expected).abs() < 0.01,
                "band at {frequency}, probe {probe}: {measured} against {expected}"
            );
        }
    }
    let mut effect = Eq::new(RATE);
    for (first, frequency, q, gain) in EQ_BANDS {
        effect.set_param(first, frequency.into());
        effect.set_param(first + 1, q.into());
        effect.set_param(first + 2, gain.into());
    }
    for probe in EQ_PROBES {
        let measured = measure_db(&mut effect, probe, 0.1);
        let expected: f64 = EQ_BANDS
            .iter()
            .map(|(_, frequency, q, gain)| {
                peaking_db(
                    probe,
                    f64::from(*frequency),
                    f64::from(*q),
                    f64::from(*gain),
                    f64::from(RATE),
                )
            })
            .sum();
        println!("eq all probe {probe}: {measured:.3} dB, expected {expected:.3}");
        assert!(
            (measured - expected).abs() < 0.02,
            "probe {probe}: {measured} against {expected}"
        );
    }
}

/// Linkwitz-Riley low and high parts of one crossover are in phase with its
/// all-pass, and their magnitudes after the bilinear warp sum to one.
fn split_parts(frequency: f64, crossover: f64) -> (f64, f64) {
    let warp = |hz: f64| (std::f64::consts::PI * hz / f64::from(RATE)).tan();
    let r4 = (warp(frequency) / warp(crossover)).powi(4);
    (1.0 / (1.0 + r4), r4 / (1.0 + r4))
}

fn four_bands(gains: [f32; 4]) -> MultibandDynamics {
    let mut effect = MultibandDynamics::new(
        MAX_FRAMES,
        2,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    effect.set_param(MultibandDynamics::LOW_CROSSOVER_HZ, (250.0).into());
    effect.set_param(MultibandDynamics::HIGH_CROSSOVER_HZ, (2000.0).into());
    effect.set_param(MultibandDynamics::TOP_CROSSOVER_HZ, (9000.0).into());
    effect.set_param(MultibandDynamics::LOW_GAIN_DB, gains[0].into());
    effect.set_param(MultibandDynamics::MID_GAIN_DB, gains[1].into());
    effect.set_param(MultibandDynamics::HIGH_GAIN_DB, gains[2].into());
    effect.set_param(MultibandDynamics::TOP_GAIN_DB, gains[3].into());
    effect.set_param(MultibandDynamics::TOP_MIX, (1.0).into());
    effect
}

fn four_band_db(frequency: f64, gains: [f32; 4]) -> f64 {
    let (low, rest) = split_parts(frequency, 250.0);
    let (mid, upper) = split_parts(frequency, 2000.0);
    let (high, top) = split_parts(frequency, 9000.0);
    let gain = |index: usize| 10f64.powf(f64::from(gains[index]) / 20.0);
    20.0 * (gain(0) * low
        + gain(1) * rest * mid
        + gain(2) * rest * upper * high
        + gain(3) * rest * upper * top)
        .log10()
}

#[test]
fn four_bands_sum_flat_and_follow_their_crossovers() {
    const PROBES: [f64; 9] = [
        60.0, 250.0, 700.0, 2000.0, 4000.0, 6500.0, 9000.0, 12000.0, 19000.0,
    ];
    for gains in [
        [0.0, 0.0, 0.0, 0.0],
        [-12.0, 0.0, 0.0, 0.0],
        [0.0, -12.0, 0.0, 0.0],
        [0.0, 0.0, -12.0, 0.0],
        [0.0, 0.0, 0.0, -12.0],
        [6.0, -3.0, 9.0, -18.0],
    ] {
        let mut effect = four_bands(gains);
        for probe in PROBES {
            let measured = measure_db(&mut effect, probe, 0.1);
            let expected = four_band_db(probe, gains);
            println!("multiband {gains:?} probe {probe}: {measured:.3} dB, expected {expected:.3}");
            assert!(
                (measured - expected).abs() < 0.05,
                "{gains:?} at {probe}: {measured} against {expected}"
            );
        }
    }
}

/// A steady tone at `frequency` through a fourth band that adjusts its own
/// detected level by `adjust`: the band detects only its part of the tone, and
/// the part other bands carry stays at unity.
fn top_curve_db(frequency: f64, input_db: f64, adjust: impl Fn(f64) -> f64) -> f64 {
    let (_, rest) = split_parts(frequency, 250.0);
    let (_, upper) = split_parts(frequency, 2000.0);
    let (_, top) = split_parts(frequency, 9000.0);
    let detected = input_db + 20.0 * (rest * upper * top).log10();
    four_band_db(frequency, [0.0, 0.0, 0.0, adjust(detected) as f32])
}

#[test]
fn fourth_band_compresses_and_expands_above_its_crossover_only() {
    // 17990 Hz walks through the sample phases every 12.5 ms, so the sampled
    // peak reaches the true one, and a 10 s release holds it between visits. A
    // tone at exactly 18 kHz repeats eight phases and can read 0.69 dB low.
    const ABOVE: f64 = 17990.0;
    const BELOW: f64 = 1000.0;
    let curve = |upper: (f32, f32), lower: (f32, f32)| {
        let mut effect = four_bands([0.0; 4]);
        effect.set_param(MultibandDynamics::TOP_UPPER_THRESHOLD_DB, upper.0.into());
        effect.set_param(MultibandDynamics::TOP_UPPER_RATIO, upper.1.into());
        effect.set_param(MultibandDynamics::TOP_LOWER_THRESHOLD_DB, lower.0.into());
        effect.set_param(MultibandDynamics::TOP_LOWER_RATIO, lower.1.into());
        effect.set_param(MultibandDynamics::TOP_ATTACK_MS, (1.0).into());
        effect.set_param(MultibandDynamics::TOP_RELEASE_MS, (10000.0).into());
        effect
    };

    let mut effect = curve((-30.0, 4.0), (-60.0, 1.0));
    let input_db = -6.0;
    let level = 10f64.powf(input_db / 20.0);
    let above = measure_db(&mut effect, ABOVE, level);
    let below = measure_db(&mut effect, BELOW, level);
    let expected = top_curve_db(ABOVE, input_db, |detected| (detected + 30.0) * -0.75);
    println!(
        "top band compressing: above {above:.3} dB, expected {expected:.3}, below {below:.3} dB"
    );
    assert!((above - expected).abs() < 0.1, "{above} against {expected}");
    assert!(expected < -17.0, "{expected}");
    assert!(below.abs() < 0.05, "{below}");

    let mut effect = curve((0.0, 1.0), (-20.0, 0.5));
    let input_db = -40.0;
    let level = 10f64.powf(input_db / 20.0);
    let above = measure_db(&mut effect, ABOVE, level);
    let below = measure_db(&mut effect, BELOW, level);
    let expected = top_curve_db(ABOVE, input_db, |detected| detected + 20.0);
    println!(
        "top band expanding: above {above:.3} dB, expected {expected:.3}, below {below:.3} dB"
    );
    assert!((above - expected).abs() < 0.1, "{above} against {expected}");
    assert!(expected < -17.0, "{expected}");
    assert!(below.abs() < 0.05, "{below}");
}

#[test]
fn fourth_band_is_off_until_mixed_in_and_returns_to_the_three_band_layout() {
    let mut used = four_bands([0.0, 0.0, 0.0, -6.0]);
    let mut fresh = MultibandDynamics::new(
        MAX_FRAMES,
        2,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut samples = noise(0xACE1_2B47, FRAMES);
    let mut other = samples.clone();
    render(&mut used, &mut samples, None, 0..CHECKPOINT, RATE);
    render(&mut fresh, &mut other, None, 0..CHECKPOINT, RATE);
    assert!(used.snapshot_size().unwrap() > fresh.snapshot_size().unwrap());
    for index in MultibandDynamics::TOP_CROSSOVER_HZ..=MultibandDynamics::TOP_MIX {
        used.set_param(index, MultibandDynamics::PARAMS[index].default_value());
    }
    render(&mut used, &mut samples, None, CHECKPOINT..FRAMES, RATE);
    render(&mut fresh, &mut other, None, CHECKPOINT..FRAMES, RATE);
    assert!(samples.iter().all(|sample| sample.is_finite()));
    assert_eq!(
        used.snapshot_size().unwrap(),
        fresh.snapshot_size().unwrap()
    );
}

/// The expander question. A slow envelope reads the sine's peak, so each level
/// below the threshold should land at `threshold + (level - threshold) / ratio`,
/// until the dynamics gain reaches its -96 dB bound.
#[test]
fn lower_ratio_below_one_expands_by_measurement() {
    let threshold = -40.0f64;
    for ratio in [0.5f32, 0.25, 0.125] {
        let mut effect = MultibandDynamics::new(
            MAX_FRAMES,
            2,
            RATE,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        effect.set_param(MultibandDynamics::LOW_CROSSOVER_HZ, (8000.0).into());
        effect.set_param(MultibandDynamics::HIGH_CROSSOVER_HZ, (16000.0).into());
        effect.set_param(
            MultibandDynamics::LOW_LOWER_THRESHOLD_DB,
            (threshold as f32).into(),
        );
        effect.set_param(MultibandDynamics::LOW_LOWER_RATIO, ratio.into());
        effect.set_param(MultibandDynamics::LOW_ATTACK_MS, (1.0).into());
        effect.set_param(MultibandDynamics::LOW_RELEASE_MS, (10_000.0).into());
        for input in [-20.0f64, -30.0, -38.0, -42.0, -46.0, -50.0, -55.0, -60.0] {
            let gain = measure_db(&mut effect, 200.0, 10f64.powf(input / 20.0));
            let output = input + gain;
            let slope = 1.0 / f64::from(ratio) - 1.0;
            let expected = input + ((input - threshold).min(0.0) * slope).max(-96.0);
            println!(
                "expander ratio {ratio} input {input} dB: output {output:.2} dB, expected {expected:.2}"
            );
            assert!(
                (output - expected).abs() < 0.5,
                "ratio {ratio} input {input}: {output} against {expected}"
            );
        }
    }
}
