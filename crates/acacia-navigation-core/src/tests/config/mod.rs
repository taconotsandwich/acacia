use super::*;

#[test]
fn default_navigation_config_serializes_round_trip() {
    let config = NavigationConfig::default();
    let table = config.to_value_table().expect("serialize");
    let restored = NavigationConfig::from_value_table(&table).expect("deserialize");
    assert_eq!(config, restored);
}
