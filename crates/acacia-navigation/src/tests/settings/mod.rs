use super::*;

#[test]
fn default_navigation_config_serializes_round_trip() {
    let config = NavigationSettings::default();
    let table = config.to_value_table().expect("serialize");
    let restored = NavigationSettings::from_value_table(&table).expect("deserialize");
    assert_eq!(config, restored);
}
