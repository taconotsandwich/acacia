#[test]
fn world_asset_hydration_is_split_from_world_loading() {
    let viewport_root = include_str!("../../../viewport.rs");
    let world_loading = include_str!("../../../viewport/world_loading.rs");
    let loading_exports = world_loading.split("#[cfg(test)]").next().unwrap();
    let hydration = include_str!("../../../viewport/world_hydration.rs");

    assert!(
        viewport_root.contains("mod world_hydration;"),
        "viewport module graph must declare world_hydration"
    );
    for token in [
        "fn hydrate_loaded_world_assets",
        "hydrate_material_assets",
        "hydrate_mesh_assets",
    ] {
        assert!(
            hydration.contains(token),
            "world_hydration must own `{token}`"
        );
        assert!(
            !loading_exports.contains(token),
            "world_loading must not own `{token}`"
        );
    }
}
