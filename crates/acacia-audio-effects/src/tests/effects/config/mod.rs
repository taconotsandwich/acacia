use super::*;

const CASES: &[(&str, AudioEffectKind)] = &[
    ("LowPass", AudioEffectKind::LowPass),
    ("HighPass", AudioEffectKind::HighPass),
    ("BandPass", AudioEffectKind::BandPass),
    ("Notch", AudioEffectKind::Notch),
    ("LowShelf", AudioEffectKind::LowShelf),
    ("HighShelf", AudioEffectKind::HighShelf),
    ("Peaking", AudioEffectKind::Peaking),
    ("Gain", AudioEffectKind::Gain),
    ("Pan", AudioEffectKind::Pan),
    ("Delay", AudioEffectKind::Delay),
    ("Compressor", AudioEffectKind::Compressor),
    ("Limiter", AudioEffectKind::Limiter),
    ("Gate", AudioEffectKind::Gate),
    ("Reverb", AudioEffectKind::Reverb),
    ("MultibandDynamics", AudioEffectKind::MultibandDynamics),
    ("Harmonizer", AudioEffectKind::Harmonizer),
];

#[test]
fn minimal_toml_fills_defaults_and_round_trips_every_config() {
    for (tag, expected_kind) in CASES {
        let source = format!("type = \"{tag}\"");
        let config: AudioEffectConfig = toml::from_str(&source).unwrap();
        assert_eq!(config.kind(), *expected_kind);

        let effect = config
            .build(512, 2, 48_000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        assert_eq!(effect.kind(), *expected_kind);
        for (index, param) in effect.params().iter().enumerate() {
            assert_eq!(
                effect.param(index).and_then(|value| crate::engine::float_value(&value)),
                Some(crate::engine::float_bounds(param).unwrap().2),
                "{tag}: {}",
                param.name
            );
        }

        let encoded = toml::to_string(&config).unwrap();
        let decoded: AudioEffectConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, config);
    }
}

#[test]
fn build_clamps_authored_values_through_the_parameter_table() {
    let config: AudioEffectConfig = toml::from_str(
        r#"
type = "Gain"
gain_db = 1000.0
"#,
    )
    .unwrap();
    let effect = config
        .build(512, 2, 48_000, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(
        effect
            .param(Gain::GAIN_DB)
            .and_then(|value| crate::engine::float_value(&value)),
        Some(crate::engine::float_bounds(&Gain::PARAMS[Gain::GAIN_DB]).unwrap().1)
    );
}

#[cfg(feature = "convolution")]
#[test]
fn convolution_config_keeps_the_ir_path_and_reports_missing_data() {
    let config: AudioEffectConfig = toml::from_str(
        r#"
type = "ConvolutionReverb"
ir = "audio/rooms/hall.wav"
mix = 0.75
gain_db = -3.0
"#,
    )
    .unwrap();
    assert_eq!(config.kind(), AudioEffectKind::ConvolutionReverb);

    let (mut missing, error) = config
        .build_with_ir(128, 2, 48_000, None, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert!(error.unwrap().to_string().contains("audio/rooms/hall.wav"));
    let mut input = [0.25, -0.5];
    missing.process(&mut input, 1, 2, 48_000, None);
    assert_eq!(input, [0.25, -0.5]);

    let (loaded, error) = config
        .build_with_ir(
            128,
            2,
            48_000,
            Some((&[1.0], 1)),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
    assert!(error.is_none());
    assert_eq!(loaded.kind(), AudioEffectKind::ConvolutionReverb);
    assert_eq!(
        loaded
            .param(ConvolutionReverb::MIX)
            .and_then(|value| crate::engine::float_value(&value)),
        Some(0.75)
    );
    assert_eq!(
        loaded
            .param(ConvolutionReverb::GAIN_DB)
            .and_then(|value| crate::engine::float_value(&value)),
        Some(-3.0)
    );

    let encoded = toml::to_string(&config).unwrap();
    let decoded: AudioEffectConfig = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded, config);
}

#[test]
fn custom_is_a_kind_without_a_config() {
    assert!(toml::from_str::<AudioEffectConfig>("type = \"Custom\"").is_err());
    assert!(matches!(
        AudioEffectConfig::for_kind(AudioEffectKind::Custom),
        Err(acacia_audio_core::AudioError::InvalidParameter {
            name: "effect kind",
            reason: "custom effects are inserted from Rust",
        })
    ));
    assert_eq!(AudioEffectKind::try_from(24).unwrap(), AudioEffectKind::Custom);
    assert!(AudioEffectKind::try_from(255).is_err());
}

#[test]
fn every_kind_with_a_config_builds_with_its_table_defaults() {
    for &kind in AudioEffectKind::ALL {
        if kind == AudioEffectKind::Custom
            || (cfg!(not(feature = "convolution")) && kind == AudioEffectKind::ConvolutionReverb)
        {
            continue;
        }
        let config = AudioEffectConfig::for_kind(kind).unwrap();
        assert_eq!(config.kind(), kind);
        let effect = config
            .build(512, 2, 48_000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        assert_eq!(effect.kind(), kind);
        for (index, param) in effect.params().iter().enumerate() {
            assert_eq!(
                effect.param(index),
                Some(crate::engine::default_value(param)),
                "{kind:?}: {}",
                param.name
            );
        }
    }
}

#[test]
fn a_minimal_toml_config_matches_the_kind_defaults() {
    for &kind in AudioEffectKind::ALL {
        if matches!(kind, AudioEffectKind::Custom | AudioEffectKind::ConvolutionReverb) {
            continue;
        }
        let minimal: AudioEffectConfig = toml::from_str(&format!("type = \"{kind:?}\"")).unwrap();
        assert_eq!(minimal, AudioEffectConfig::for_kind(kind).unwrap(), "{kind:?}");
    }
}
