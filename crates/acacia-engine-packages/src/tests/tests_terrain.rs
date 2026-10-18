#[test]
fn terrain_managed_server_features_are_data_only() {
    assert_eq!(
        cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "internal-server-terrain"),
        [
            "dep:acacia-terrain-runtime",
            "acacia-terrain-runtime/runtime",
            "dimension-3d",
            "acacia-script-cs?/acacia-terrain3d",
        ]
    );
    let terrain = package_spec("acacia-terrain3d").unwrap();
    assert!(!terrain.managed_feature_inherits_requires);
    assert_eq!(
        cargo_feature_entries(ACACIA_SCRIPTING_CARGO_TOML, "acacia-terrain3d"),
        ["dimension-3d", "acacia-scripting-ffi/acacia-terrain3d"]
    );
    assert_eq!(
        cargo_feature_entries(ACACIA_SCRIPTING_FFI_CARGO_TOML, "acacia-terrain3d"),
        ["dimension-3d", "dep:acacia-terrain"]
    );

    let scripting_ffi_manifest =
        toml::from_str::<toml::Value>(ACACIA_SCRIPTING_FFI_CARGO_TOML).unwrap();
    let scripting_terrain_features = scripting_ffi_manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .and_then(|dependencies| dependencies.get("acacia-terrain"))
        .and_then(toml::Value::as_table)
        .and_then(|dependency| dependency.get("features"))
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(
        scripting_terrain_features,
        &[toml::Value::String("runtime".to_string())]
    );
    let terrain_ffi = cargo_feature_entries(ACACIA_TERRAIN_CARGO_TOML, "ffi");
    assert!(!terrain_ffi.contains(&"runtime-render".to_string()));

    let client_terrain = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-terrain3d");
    assert!(client_terrain.contains(&"acacia-rendering3d".to_string()));
    assert!(client_terrain.contains(&"acacia-terrain-runtime/runtime-render".to_string()));
}
