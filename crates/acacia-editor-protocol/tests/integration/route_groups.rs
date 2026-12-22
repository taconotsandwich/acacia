use acacia_editor_protocol::routes::{ROUTE_GROUPS, api, route_count, route_specs};

#[test]
fn route_count_counts_every_route_spec() {
    crate::initialize_editor_registry();
    assert_eq!(route_count(), route_specs().count());
}

#[test]
fn the_asset_routes_split_where_package_groups_join() {
    crate::initialize_editor_registry();
    assert!(
        ROUTE_GROUPS.iter().all(|group| !group.is_empty()),
        "a route group is empty"
    );
    let firsts: Vec<&str> = ROUTE_GROUPS
        .iter()
        .filter_map(|group| group.first())
        .map(|spec| spec.api)
        .collect();
    for api in [
        api::EDITOR_SESSION_ASSETS_CREATE_ANIMATION_CLIP,
        api::EDITOR_SESSION_ASSETS_START_ASSET_EDITING,
    ] {
        assert!(firsts.contains(&api), "no route group starts at {api}");
    }
}
