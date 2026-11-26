use super::*;

#[test]
fn tremolo_reaches_the_requested_depth_on_both_channels() {
    let mut effect = Tremolo::new();
    effect.set_param(Tremolo::RATE_HZ, (10.0).into());
    effect.set_param(Tremolo::DEPTH, (1.0).into());
    let mut buffer = [1.0; 2_000];
    effect.process(&mut buffer, 1_000, 2, 1_000, None);
    let minimum = buffer.iter().copied().fold(f32::INFINITY, f32::min);
    let maximum = buffer.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!(minimum < 0.001);
    assert!(maximum > 0.999);
    assert!(
        buffer
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| frame[0] == frame[1])
    );
}

#[test]
fn bitcrusher_quantizes_and_holds_samples_without_introducing_dc_on_silence() {
    let mut effect = Bitcrusher::new();
    effect.set_param(Bitcrusher::BITS, (2.0).into());
    let mut samples = [-1.0, -0.6, -0.4, -0.1, 0.0, 0.1, 0.4, 0.6, 1.0];
    effect.process(&mut samples, 9, 1, SAMPLE_RATE, None);
    assert_eq!(samples, [-1.0, -0.5, -0.5, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5]);
    effect.reset();
    effect.set_param(Bitcrusher::DOWNSAMPLE, (2.0).into());
    let mut samples = [0.5, -0.5, 0.0, 0.5];
    effect.process(&mut samples, 4, 1, SAMPLE_RATE, None);
    assert_eq!(samples, [0.5, 0.5, 0.0, 0.0]);
}

#[test]
fn modulation_delays_put_an_impulse_at_the_configured_delay() {
    let mut effects: Vec<Box<dyn DspEffect>> = vec![
        Box::new(Chorus::new(1, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap()),
        Box::new(Flanger::new(1, SAMPLE_RATE, &acacia_audio_core::AudioMemory::default()).unwrap()),
    ];
    for effect in &mut effects {
        effect.set_param(Chorus::DEPTH_MS, (0.0).into());
        effect.set_param(Chorus::DELAY_MS, (10.0).into());
        effect.set_param(Chorus::FEEDBACK, (0.0).into());
        effect.set_param(Chorus::MIX, (1.0).into());
        let mut samples = [0.0; 600];
        samples[0] = 1.0;
        effect.process(&mut samples, 600, 1, SAMPLE_RATE, None);
        assert!((samples[480] - 1.0).abs() < 0.001);
        assert!(samples[..479].iter().all(|sample| sample.abs() < 0.001));
    }
}

#[test]
fn equalizer_applies_the_authored_gain_at_the_band_center() {
    let mut effect = Eq::new(SAMPLE_RATE);
    effect.set_param(Eq::LOW_MID_GAIN_DB, (6.0).into());
    let mut samples: Vec<_> = (0..4_800)
        .map(|frame| {
            (std::f32::consts::TAU * 500.0 * frame as f32 / SAMPLE_RATE as f32).sin() * 0.25
        })
        .collect();
    let input_energy: f32 = samples[2_400..].iter().map(|sample| sample * sample).sum();
    effect.process(&mut samples, 4_800, 1, SAMPLE_RATE, None);
    let output_energy: f32 = samples[2_400..].iter().map(|sample| sample * sample).sum();
    assert!(((output_energy / input_energy).sqrt() - 10.0f32.powf(6.0 / 20.0)).abs() < 0.01);
}

#[test]
fn distortion_saturates_symmetrically() {
    let mut effect = Distortion::new();
    let mut samples = [-100.0, -0.2, 0.0, 0.2, 100.0];
    effect.process(&mut samples, 5, 1, SAMPLE_RATE, None);
    assert_eq!(samples[0], -samples[4]);
    assert_eq!(samples[1], -samples[3]);
    assert_eq!(samples[2], 0.0);
    assert!(samples.iter().all(|sample| sample.abs() < 0.51));
}

#[test]
fn effect_state_is_continuous_across_callback_sizes() {
    for tag in ["Chorus", "Flanger", "Phaser", "Tremolo", "Bitcrusher", "Eq"] {
        let config: DspEffectConfig = toml::from_str(&format!("type = \"{tag}\"\n")).unwrap();
        let mut whole = config
            .build(
                4_096,
                2,
                SAMPLE_RATE,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
        let mut chunked = config
            .build(
                4_096,
                2,
                SAMPLE_RATE,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
        let mut expected: Vec<_> = (0..8_192)
            .map(|sample| (sample as f32 * 0.031).sin())
            .collect();
        let mut actual = expected.clone();
        whole.process(&mut expected, 4_096, 2, SAMPLE_RATE, None);
        for chunk in actual.chunks_mut(194) {
            chunked.process(chunk, chunk.len() / 2, 2, SAMPLE_RATE, None);
        }
        assert_eq!(actual, expected, "{tag}");
    }
}
