#[test]
fn tilemap_managed_server_features_are_data_only() {
    let tilemap = package_spec("acacia-tilemap").unwrap();
    assert!(!tilemap.managed_feature_inherits_requires);

    assert_eq!(
        cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "internal-server-tilemap"),
        [
            "dep:acacia-tilemap",
            "dimension-2d",
            "acacia-script-cs?/acacia-tilemap",
        ]
    );
    assert_eq!(
        cargo_feature_entries(ACACIA_SCRIPTING_CARGO_TOML, "acacia-tilemap"),
        ["dimension-2d", "acacia-scripting-ffi/acacia-tilemap"]
    );
    assert_eq!(
        cargo_feature_entries(ACACIA_SCRIPTING_FFI_CARGO_TOML, "acacia-tilemap"),
        ["dimension-2d", "dep:acacia-tilemap"]
    );

    let tilemap_ffi = cargo_feature_entries(ACACIA_TILEMAP_CARGO_TOML, "ffi");
    assert!(!tilemap_ffi.contains(&"render".to_string()));

    let scripting_ffi_manifest = ACACIA_SCRIPTING_FFI_CARGO_TOML
        .parse::<toml::Value>()
        .unwrap();
    let scripting_tilemap_dependency = scripting_ffi_manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .and_then(|dependencies| dependencies.get("acacia-tilemap"))
        .and_then(toml::Value::as_table)
        .unwrap();
    assert_eq!(
        scripting_tilemap_dependency
            .get("default-features")
            .and_then(toml::Value::as_bool),
        Some(false)
    );

    let client_tilemap = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-tilemap");
    assert!(client_tilemap.contains(&"acacia-rendering2d".to_string()));
    assert!(client_tilemap.contains(&"acacia-tilemap/render".to_string()));
}
