use super::*;

#[test]
fn layer_zero_requires_an_explicit_name() {
    let table: Table = toml::from_str("layer_names = \",Gameplay\"\n").unwrap();
    let error = RenderLayerSettings::from_value_table(&table).unwrap_err();
    assert!(error.to_string().contains("layer 0 must have a name"));
}

#[test]
fn layer_names_reject_wrong_types_and_more_than_32_entries() {
    let mut wrong_type = Table::new();
    wrong_type.insert("layer_names".to_string(), Value::Integer(1));
    assert!(RenderLayerSettings::from_value_table(&wrong_type).is_err());

    let mut too_many = Table::new();
    too_many.insert(
        "layer_names".to_string(),
        Value::String((0..33).map(|index| format!("L{index}")).collect::<Vec<_>>().join(",")),
    );
    assert!(RenderLayerSettings::from_value_table(&too_many).is_err());
}

#[test]
fn collision_presets_roundtrip_and_reject_invalid_masks() {
    let table: Table =
        toml::from_str("layer_names = \"Default,Enemy\"\n[presets.Player]\nmembership = 1\nmask = 2\n").unwrap();
    let settings = CollisionSettings::from_value_table(&table).unwrap();
    assert_eq!(settings.presets()["Player"], CollisionFilter { membership: 1, mask: 2 });
    assert_eq!(
        CollisionSettings::from_value_table(&settings.to_value_table().unwrap()).unwrap(),
        settings
    );
    let table: Table = toml::from_str("[presets.Player]\nmembership = -1\nmask = 2\n").unwrap();
    assert!(CollisionSettings::from_value_table(&table).is_err());
}

#[test]
fn zone_layers_apply_their_own_names_and_round_trip() {
    let table: Table = toml::from_str("layer_names = \"Default,Water\"\n").unwrap();
    let settings = ZoneLayerSettings::from_value_table(&table).unwrap();
    assert_eq!(ZoneLayerSettings::KEY, "zone_layers");
    assert_eq!(
        ZoneLayerSettings::from_value_table(&settings.to_value_table().unwrap()).unwrap(),
        settings
    );

    let mut world = World::new();
    let apply = settings.clone().prepare_apply(&world).unwrap();
    apply(&mut world);
    assert_eq!(world.resource::<ZoneLayerNames>().get(1), Some("Water"));
    assert_eq!(*world.resource::<ZoneLayerSettings>(), settings);
    assert!(world.get_resource::<RenderLayerNames>().is_none());
    assert!(world.get_resource::<PhysicsLayerNames>().is_none());
}

#[test]
fn minimal_plugins_register_zone_layer_settings() {
    let mut app = crate::App::new();
    app.add_plugins(crate::MinimalPlugins);
    let registry = app.world.resource::<crate::SettingsRegistry>();
    assert!(registry.get(ZoneLayerSettings::KEY).is_some());
}

#[test]
fn collision_presets_need_a_trimmed_name_other_than_custom() {
    for name in ["", " ", " Player", "Player ", "Custom"] {
        let mut filter = Table::new();
        filter.insert("membership".to_string(), Value::Integer(1));
        filter.insert("mask".to_string(), Value::Integer(2));
        let mut presets = Table::new();
        presets.insert(name.to_string(), Value::Table(filter));
        let mut table = Table::new();
        table.insert("presets".to_string(), Value::Table(presets));

        let error = CollisionSettings::from_value_table(&table).unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid value for 'presets': preset name must be nonempty, trimmed, and different from Custom",
            "{name:?}"
        );
    }
}
