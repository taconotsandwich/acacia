#[test]
fn tilemap_managed_server_features_are_data_only() {
    let tilemap = package_spec("acacia-tilemap").unwrap();
    assert!(!tilemap.managed_feature_inherits_requires);

    assert_eq!(
        cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "internal-server-tilemap"),
        [
            "dep:acacia-tilemap",
            "acacia-tilemap/tilemap2d",
            "dimension-2d",
            "acacia-script-cs?/acacia-tilemap",
        ]
    );
    assert_eq!(
        cargo_feature_entries(ACACIA_SCRIPTING_CARGO_TOML, "acacia-tilemap"),
        ["dimension-2d", "dep:acacia-tilemap-ffi"]
    );

    let scripting_manifest = toml::from_str::<toml::Value>(ACACIA_SCRIPTING_CARGO_TOML).unwrap();
    assert!(
        scripting_manifest
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .and_then(|dependencies| dependencies.get("acacia-tilemap"))
            .is_none(),
        "acacia-script-cs must reach tilemap only via acacia-tilemap-ffi"
    );

    for manifest in [
        ACACIA_RUNTIME_CARGO_TOML,
        ACACIA_TILEMAP_FFI_CARGO_TOML,
        ACACIA_TILEMAP3D_FFI_CARGO_TOML,
    ] {
        let manifest = toml::from_str::<toml::Value>(manifest).unwrap();
        let tilemap_dependency = manifest
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .and_then(|dependencies| dependencies.get("acacia-tilemap"))
            .and_then(toml::Value::as_table)
            .unwrap();
        assert_eq!(
            tilemap_dependency
                .get("default-features")
                .and_then(toml::Value::as_bool),
            Some(false)
        );
    }

    let client_tilemap = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-tilemap");
    assert!(client_tilemap.iter().any(|i| i == "acacia-rendering2d"));
    assert!(client_tilemap.iter().any(|i| i == "acacia-tilemap/render"));
}

#[test]
fn tilemap3d_package_requires_rendering3d_and_weakly_enables_physics3d() {
    use CargoFeatureContext::{EditorManifest, Runtime};

    let tilemap3d = package_spec("acacia-tilemap3d").unwrap();
    assert_eq!(tilemap3d.requires, ["acacia-rendering3d"]);
    assert!(!tilemap3d.managed_feature_inherits_requires);
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-tilemap3d"),
        ["internal-server-tilemap3d"]
    );

    let client = generated_cargo_feature_entries_for_package(Runtime, "acacia-tilemap3d");
    assert!(client.iter().any(|i| i == "acacia-rendering3d"));
    assert!(client.iter().any(|i| i == "dep:acacia-tilemap"));
    assert!(client.iter().any(|i| i == "acacia-tilemap?/render-3d"));

    // Chunk colliders and navmesh sources build only where the physics and
    // navigation packages are on, through weak forwards.
    let physics = generated_cargo_feature_entries_for_package(Runtime, "acacia-physics3d");
    assert!(physics.iter().any(|i| i == "acacia-tilemap?/physics-3d"));
    let navigation = generated_cargo_feature_entries_for_package(Runtime, "acacia-navigation3d");
    assert!(navigation.iter().any(|i| i == "acacia-tilemap?/navigation-3d"));
    let manifest = generated_cargo_feature_entries_for_package(EditorManifest, "acacia-physics3d");
    assert!(manifest.iter().any(|i| i == "acacia-tilemap?/physics-3d"));
}
