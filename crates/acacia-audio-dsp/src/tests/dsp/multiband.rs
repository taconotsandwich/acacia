use super::*;

const RATE: u32 = 48_000;

fn tone(hz: f32, amplitude: f32, rate: u32) -> Vec<f32> {
    (0..rate)
        .map(|i| {
            (std::f64::consts::TAU * f64::from(hz) * f64::from(i) / f64::from(rate)).sin() as f32
                * amplitude
        })
        .collect()
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
        as f32
}

fn response(effect: &mut MultibandDynamics, hz: f32, amplitude: f32, rate: u32) -> f32 {
    effect.reset();
    let mut samples = tone(hz, amplitude, rate);
    let input = rms(&samples[samples.len() / 2..]);
    effect.process(&mut samples, rate as usize, 1, rate, None);
    gain_to_db(rms(&samples[samples.len() / 2..]) / input)
}

#[test]
fn crossovers_reconstruct_flat_magnitude_including_both_split_frequencies() {
    for rate in [44_100, 48_000, 96_000, 192_000] {
        let mut effect = MultibandDynamics::new(
            512,
            MAX_CHANNELS,
            rate,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        for hz in [20.0, 100.0, 200.0, 500.0, 1500.0, 3000.0, 6000.0, 16_000.0] {
            let db = response(&mut effect, hz, 0.5, rate);
            assert!(db.abs() < 0.08, "{rate} Hz, {hz} Hz: {db} dB");
        }
    }
}

#[test]
fn gain_changes_only_the_requested_band_and_stays_aligned_at_crossovers() {
    let mut effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    effect.set_param(MultibandDynamics::LOW_GAIN_DB, (-12.0).into());
    assert!((response(&mut effect, 40.0, 0.5, RATE) + 12.0).abs() < 0.1);
    assert!(response(&mut effect, 1500.0, 0.5, RATE).abs() < 0.01);
    assert!(response(&mut effect, 8000.0, 0.5, RATE).abs() < 0.01);
    let expected_at_split = gain_to_db((db_to_gain(-12.0) + 1.0) * 0.5);
    assert!((response(&mut effect, 200.0, 0.5, RATE) - expected_at_split).abs() < 0.02);
    effect.set_param(MultibandDynamics::LOW_GAIN_DB, (0.0).into());
    effect.set_param(MultibandDynamics::HIGH_GAIN_DB, (-12.0).into());
    assert!(response(&mut effect, 40.0, 0.5, RATE).abs() < 0.01);
    assert!((response(&mut effect, 14_000.0, 0.5, RATE) + 12.0).abs() < 0.1);
}

#[test]
fn above_and_below_threshold_curves_compress_and_expand() {
    let mut effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    effect.set_param(MultibandDynamics::LOW_ATTACK_MS, (0.0).into());
    effect.set_param(MultibandDynamics::LOW_RELEASE_MS, (0.0).into());
    effect.set_param(MultibandDynamics::LOW_UPPER_THRESHOLD_DB, (-20.0).into());
    effect.set_param(MultibandDynamics::LOW_LOWER_THRESHOLD_DB, (-40.0).into());
    for (upper_ratio, lower_ratio, input_db, expected_db) in [
        (4.0, 1.0, 0.0, -15.0),
        (0.5, 1.0, -10.0, 0.0),
        (1.0, 4.0, -60.0, -45.0),
        (1.0, 0.5, -50.0, -60.0),
        (4.0, 4.0, -30.0, -30.0),
    ] {
        effect.set_param(MultibandDynamics::LOW_UPPER_RATIO, upper_ratio.into());
        effect.set_param(MultibandDynamics::LOW_LOWER_RATIO, lower_ratio.into());
        let input = db_to_gain(input_db);
        let output_db = gain_to_db(input * effect.band_gain(0, &[input]));
        assert!(
            (output_db - expected_db).abs() < 0.001,
            "{input_db}: {output_db}"
        );
    }
    effect.set_param(MultibandDynamics::LOW_LOWER_RATIO, (20.0).into());
    assert_eq!(effect.band_gain(0, &[0.0]) * 0.0, 0.0);
    assert!(effect.band_gain(0, &[1e-10]) <= db_to_gain(36.0));
}

#[test]
fn band_compression_reduces_loud_signal_without_compressing_distant_bands() {
    let mut effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    effect.set_param(MultibandDynamics::LOW_UPPER_THRESHOLD_DB, (-20.0).into());
    effect.set_param(MultibandDynamics::LOW_UPPER_RATIO, (4.0).into());
    effect.set_param(MultibandDynamics::LOW_ATTACK_MS, (0.0).into());
    effect.set_param(MultibandDynamics::LOW_RELEASE_MS, (10_000.0).into());
    let low = response(&mut effect, 40.0, 1.0, RATE);
    assert!((-15.1..-14.0).contains(&low), "{low}");
    assert!(response(&mut effect, 6000.0, 1.0, RATE).abs() < 0.01);
}

#[test]
fn attack_release_follow_the_configured_settling_time_and_link_channels() {
    let mut effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        1000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    effect.set_param(MultibandDynamics::LOW_ATTACK_MS, (10.0).into());
    effect.set_param(MultibandDynamics::LOW_RELEASE_MS, (100.0).into());
    for _ in 0..10 {
        effect.band_gain(0, &[1.0, 0.1]);
    }
    assert!((effect.envelopes[0] - 0.999).abs() < 1e-6);
    for _ in 0..100 {
        effect.band_gain(0, &[0.0, 0.0]);
    }
    assert!((effect.envelopes[0] - 0.000999).abs() < 1e-7);

    let mut effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    effect.set_param(MultibandDynamics::LOW_UPPER_RATIO, (4.0).into());
    effect.set_param(MultibandDynamics::MID_UPPER_RATIO, (4.0).into());
    effect.set_param(MultibandDynamics::HIGH_UPPER_RATIO, (4.0).into());
    let mut stereo: Vec<_> = tone(500.0, 1.0, RATE)
        .iter()
        .flat_map(|x| [*x, *x * 0.25])
        .collect();
    effect.process(&mut stereo, RATE as usize, 2, RATE, None);
    for frame in stereo.as_chunks::<2>().0 {
        assert!((frame[1] - frame[0] * 0.25).abs() < 1e-6);
    }
}

#[test]
fn callback_partition_reset_format_changes_and_tail_are_consistent() {
    let mut whole = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut chunked = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    whole.set_param(MultibandDynamics::MID_LOWER_RATIO, (2.0).into());
    chunked.set_param(MultibandDynamics::MID_LOWER_RATIO, (2.0).into());
    let source = tone(1300.0, 0.01, RATE);
    let mut a = source.clone();
    let mut b = source.clone();
    whole.process(&mut a, source.len(), 1, RATE, None);
    for chunk in b.chunks_mut(37) {
        chunked.process(chunk, chunk.len(), 1, RATE, None);
    }
    assert_eq!(a, b);
    whole.reset();
    b.copy_from_slice(&source);
    whole.process(&mut b, source.len(), 1, RATE, None);
    assert_eq!(a, b);
    let mut changed = [1.0; 128];
    let mut fresh = changed;
    let mut new_effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        44_100,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    new_effect.set_param(MultibandDynamics::MID_LOWER_RATIO, (2.0).into());
    whole.process(&mut changed, 64, 2, 44_100, None);
    new_effect.process(&mut fresh, 64, 2, 44_100, None);
    assert_eq!(changed, fresh);
    let tail_frames = whole.tail_samples();
    let mut tail = vec![0.0; tail_frames * 2];
    whole.process(&mut tail, tail_frames, 2, 44_100, None);
    assert!(tail[tail.len() - 100..].iter().all(|x| x.abs() < 1e-10));
    assert_eq!(whole.latency_frames(), 0);
}

#[test]
fn requested_values_stay_queryable_when_crossovers_or_thresholds_cross() {
    let mut effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    effect.set_param(MultibandDynamics::LOW_CROSSOVER_HZ, (3000.0).into());
    effect.set_param(MultibandDynamics::HIGH_CROSSOVER_HZ, (200.0).into());
    assert!(response(&mut effect, 200.0, 0.5, RATE).abs() < 0.01);
    assert_eq!(
        effect.param(0).and_then(|value| value.float()),
        Some(3000.0)
    );
    assert_eq!(effect.param(1).and_then(|value| value.float()), Some(200.0));
    effect.set_param(MultibandDynamics::LOW_UPPER_THRESHOLD_DB, (-40.0).into());
    effect.set_param(MultibandDynamics::LOW_LOWER_THRESHOLD_DB, (-20.0).into());
    effect.set_param(MultibandDynamics::LOW_LOWER_RATIO, (2.0).into());
    effect.set_param(MultibandDynamics::LOW_ATTACK_MS, (0.0).into());
    effect.set_param(MultibandDynamics::LOW_RELEASE_MS, (0.0).into());
    effect.reset();
    assert!((gain_to_db(effect.band_gain(0, &[db_to_gain(-50.0)])) - 5.0).abs() < 0.001);
    assert_eq!(
        effect
            .param(MultibandDynamics::LOW_LOWER_THRESHOLD_DB)
            .and_then(|value| value.float()),
        Some(-20.0)
    );
}

#[test]
fn extra_channels_and_partial_frames_pass_through_without_allocations() {
    let mut effect = MultibandDynamics::new(
        512,
        MAX_CHANNELS,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let channels = acacia_audio_core::MAX_AUDIO_CHANNELS + 2;
    let mut buffer = vec![0.5; channels * 2 + 1];
    let operations = crate::test_allocation::measure_memory_operations(|| {
        effect.process(&mut buffer, 2, channels, RATE, None);
        effect.set_param(0, (10.0).into());
        effect.set_param(1, (20_000.0).into());
        effect.process(&mut buffer, 2, channels, 8000, None);
        effect.reset();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(&buffer[channels - 2..channels], &[0.5, 0.5]);
    assert_eq!(&buffer[channels * 2 - 2..], &[0.5, 0.5, 0.5]);
    assert!(buffer.iter().all(|x| x.is_finite()));
}

#[test]
fn authored_bands_build_and_round_trip_with_parameter_clamping() {
    let config: crate::DspEffectConfig = toml::from_str(
        r#"
type = "MultibandDynamics"
low_crossover_hz = 250.0
high_crossover_hz = 2500.0
bands = [{upper_ratio = 4.0}, {lower_ratio = 2.0}, {gain_db = 100.0}]
"#,
    )
    .unwrap();
    let effect = config
        .build(512, 2, RATE, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(
        effect
            .param(MultibandDynamics::LOW_CROSSOVER_HZ)
            .and_then(|value| value.float()),
        Some(250.0)
    );
    assert_eq!(
        effect
            .param(MultibandDynamics::LOW_UPPER_RATIO)
            .and_then(|value| value.float()),
        Some(4.0)
    );
    assert_eq!(
        effect
            .param(MultibandDynamics::MID_LOWER_RATIO)
            .and_then(|value| value.float()),
        Some(2.0)
    );
    assert_eq!(
        effect
            .param(MultibandDynamics::HIGH_GAIN_DB)
            .and_then(|value| value.float()),
        Some(24.0)
    );
    let encoded = toml::to_string(&config).unwrap();
    assert_eq!(
        toml::from_str::<crate::DspEffectConfig>(&encoded).unwrap(),
        config
    );
}

#[test]
#[ignore = "measure multiband cost on the validation host"]
fn multiband_render_cost() {
    for lookahead in [0.0, 5.0, 10.0] {
        let mut effect = MultibandDynamics::new(
            512,
            MAX_CHANNELS,
            RATE,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        for index in [
            MultibandDynamics::LOW_UPPER_RATIO,
            MultibandDynamics::MID_UPPER_RATIO,
            MultibandDynamics::HIGH_UPPER_RATIO,
        ] {
            effect.set_param(index, (4.0).into());
        }
        effect.set_param(MultibandDynamics::LOOKAHEAD_MS, lookahead.into());
        let input: Vec<_> = tone(1000.0, 1.0, RATE)[..512]
            .iter()
            .flat_map(|x| [*x, *x])
            .collect();
        let mut buffer = [0.0; 1024];
        let blocks = 10 * RATE as usize / 512;
        let start = std::time::Instant::now();
        for _ in 0..blocks {
            buffer.copy_from_slice(&input);
            effect.process(std::hint::black_box(&mut buffer), 512, 2, RATE, None);
            std::hint::black_box(&buffer);
        }
        eprintln!(
            "multiband lookahead {lookahead} ms: {:.3} ms per second of stereo PCM",
            start.elapsed().as_secs_f64() * 100.0
        );
    }
}
