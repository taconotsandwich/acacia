use super::*;

#[test]
fn each_environment_effect_survives_authoring_and_serde_independently() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Authored {
        effects: EnvironmentEffects,
    }

    for bits in 0..=EnvironmentEffects::ALL.bits() {
        let effects = EnvironmentEffects::from_bits(bits).unwrap();
        let mut table = Table::new();
        EnvironmentEffects::encode_group(&effects, "Effects", &mut table);
        assert_eq!(table.len(), 4);
        assert_eq!(
            EnvironmentEffects::decode_group("Camera", "Effects", &table).unwrap(),
            effects
        );
        let encoded = toml::to_string(&Authored { effects }).unwrap();
        assert_eq!(
            toml::from_str::<Authored>(&encoded).unwrap().effects,
            effects
        );
        assert_eq!((effects | !effects), EnvironmentEffects::ALL);
        assert_eq!((effects & !effects), EnvironmentEffects::NONE);
    }
    for bits in 16..=u8::MAX {
        assert!(EnvironmentEffects::from_bits(bits).is_none());
        assert!(toml::from_str::<Authored>(&format!("effects = {bits}")).is_err());
    }
}

#[test]
fn omitted_effect_toggles_default_to_enabled_and_bad_values_are_rejected() {
    let mut table = Table::new();
    assert_eq!(EnvironmentEffects::default(), EnvironmentEffects::ALL);
    assert_eq!(
        EnvironmentEffects::decode_group("Camera", "Effects", &table).unwrap(),
        EnvironmentEffects::ALL
    );
    table.insert("EffectsFog".into(), acacia_binary::Value::Boolean(false));
    assert_eq!(
        EnvironmentEffects::decode_group("Camera", "Effects", &table).unwrap(),
        !EnvironmentEffects::FOG
    );
    table.insert("EffectsSky".into(), acacia_binary::Value::Integer(1));
    assert!(EnvironmentEffects::decode_group("Camera", "Effects", &table).is_err());
}
