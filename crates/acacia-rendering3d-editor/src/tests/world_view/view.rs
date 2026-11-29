#[test]
fn mesh_and_material_hydration_is_owned_by_the_package_view() {
    let view_src = include_str!("../../world_view/view.rs");

    for token in ["hydrate_material_assets", "hydrate_mesh_assets"] {
        assert!(view_src.contains(token), "3D World View must own `{token}`");
    }
}
