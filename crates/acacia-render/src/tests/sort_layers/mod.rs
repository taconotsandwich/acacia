use super::*;

#[test]
fn default_sort_layers_match_spec() {
    let s = SortLayers::defaults();
    assert_eq!(s.0, vec!["Default".to_string(), "UI".to_string()]);
    assert_eq!(s.name(0), Some("Default"));
    assert_eq!(s.name(1), Some("UI"));
    assert_eq!(s.name(2), None);
}

#[test]
fn index_of_returns_layer_index() {
    let s = SortLayers::defaults();
    assert_eq!(s.index_of("Default"), Some(0));
    assert_eq!(s.index_of("UI"), Some(1));
}

#[test]
fn index_of_returns_none_for_unknown_name() {
    let s = SortLayers::defaults();
    assert_eq!(s.index_of("missing"), None);
    assert_eq!(s.index_of(""), None);
}

#[test]
fn try_index_of_errors_on_miss() {
    let s = SortLayers::defaults();
    assert!(s.try_index_of("Default").is_ok());
    let err = s.try_index_of("missing").unwrap_err();
    assert_eq!(err.name, "missing");
}

#[test]
fn lookup_or_warn_returns_zero_on_miss() {
    let s = SortLayers::defaults();
    assert_eq!(s.lookup_or_warn("Default"), 0);
    assert_eq!(s.lookup_or_warn("UI"), 1);
    assert_eq!(s.lookup_or_warn("typo"), 0);
}

#[test]
fn sort_layer_settings_round_trip_and_apply() {
    let table: Table =
        toml::from_str("type = \"SortLayerSettingsAsset\"\nlayers = [\"Background\", \"Default\", \"UI\"]").unwrap();
    let settings = SortLayerSettings::from_settings_table(&table).unwrap();
    assert_eq!(settings.layers, vec!["Background", "Default", "UI"]);

    let mut world = World::new();
    let apply = settings.clone().prepare_apply(&world).unwrap();
    apply(&mut world);
    assert_eq!(
        world.resource::<SortLayers>().0,
        vec!["Background".to_string(), "Default".to_string(), "UI".to_string()]
    );
    assert_eq!(
        SortLayerSettings::from_value_table(&settings.to_value_table().unwrap())
            .unwrap()
            .layers,
        settings.layers
    );
}

#[test]
fn sort_layer_settings_reject_empty_duplicate_or_overflow() {
    let empty: Table = toml::from_str("layers = []").unwrap();
    assert!(SortLayerSettings::from_value_table(&empty).is_err());

    let dup: Table = toml::from_str("layers = [\"Default\", \"Default\"]").unwrap();
    assert!(SortLayerSettings::from_value_table(&dup).is_err());

    let blank: Table = toml::from_str("layers = [\" \"]").unwrap();
    assert!(SortLayerSettings::from_value_table(&blank).is_err());

    let mut many = Vec::with_capacity(257);
    for i in 0..257 {
        many.push(format!("\"L{i}\""));
    }
    let overflow: Table = toml::from_str(&format!("layers = [{}]", many.join(", "))).unwrap();
    assert!(SortLayerSettings::from_value_table(&overflow).is_err());
}
