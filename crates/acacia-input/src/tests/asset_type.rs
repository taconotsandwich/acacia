use super::INPUT_ACTION_MAP_ASSET_TYPE;

#[test]
fn the_catalog_lists_the_input_action_map_asset_type_under_the_input_package() {
    let input = acacia_engine_packages::package_spec("acacia-input").unwrap();

    assert!(input.asset_types.contains(&INPUT_ACTION_MAP_ASSET_TYPE));
}
