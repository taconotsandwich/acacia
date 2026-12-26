#[test]
fn tilemap_managed_server_features_are_data_only() {
    assert_eq!(
        cargo_feature_entries("acacia-runtime", "internal-server-tilemap"),
        [
            "dep:acacia-tilemap",
            "acacia-tilemap?/tilemap2d",
            "dimension-2d",
            "dep:acacia-tilemap2d-ffi",
        ]
    );

    for crate_name in ["acacia-runtime", "acacia-tilemap2d-ffi"] {
        assert!(
            !cargo_manifest(crate_name).dependencies["acacia-tilemap"].default_features,
            "{crate_name} must take acacia-tilemap without default features"
        );
    }
    for crate_name in ["acacia-runtime", "acacia-tilemap3d-ffi"] {
        assert!(
            !cargo_manifest(crate_name).dependencies["acacia-tilemap3d"].default_features,
            "{crate_name} must take acacia-tilemap3d without default features"
        );
    }

    let client_tilemap = cargo_feature_entries("acacia-runtime", "acacia-tilemap");
    assert!(client_tilemap.iter().any(|i| i == "acacia-rendering2d"));
    assert!(client_tilemap.iter().any(|i| i == "acacia-tilemap/render"));
    assert!(client_tilemap.iter().any(|i| i == "dep:acacia-tilemap2d-ffi"));
}

#[test]
fn tilemap3d_package_requires_rendering3d_and_weakly_enables_physics3d() {
    use CargoFeatureContext::{EditorManifest, Runtime};

    let tilemap3d = package_spec("acacia-tilemap3d").unwrap();
    assert_eq!(tilemap3d.requires, ["acacia-rendering3d"]);
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-tilemap3d"),
        ["internal-server-tilemap3d"]
    );

    let client = generated_cargo_feature_entries_for_package(Runtime, "acacia-tilemap3d");
    assert!(client.iter().any(|i| i == "acacia-rendering3d"));
    assert!(client.iter().any(|i| i == "dep:acacia-tilemap3d"));
    assert!(client.iter().any(|i| i == "acacia-tilemap3d?/render-3d"));

    // Chunk colliders and navmesh sources build only where the physics and
    // navigation packages are on, through weak forwards.
    let physics = generated_cargo_feature_entries_for_package(Runtime, "acacia-physics3d");
    assert!(physics.iter().any(|i| i == "acacia-tilemap3d?/physics-3d"));
    let navigation = generated_cargo_feature_entries_for_package(Runtime, "acacia-navigation3d");
    assert!(navigation.iter().any(|i| i == "acacia-render3d?/navigation-3d"));
    assert!(navigation.iter().any(|i| i == "acacia-tilemap3d?/navigation-3d"));
    let facade_navigation =
        generated_cargo_feature_entries_for_package(CargoFeatureContext::Facade, "acacia-navigation3d");
    assert!(facade_navigation.iter().any(|i| i == "acacia-render3d?/navigation-3d"));
    let manifest = generated_cargo_feature_entries_for_package(EditorManifest, "acacia-physics3d");
    assert!(manifest.iter().any(|i| i == "acacia-tilemap3d?/physics-3d"));
}
