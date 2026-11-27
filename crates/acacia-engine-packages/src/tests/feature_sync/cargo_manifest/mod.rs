use super::*;

#[test]
fn target_specific_dependencies_are_part_of_the_manifest_model() {
    let manifest = toml::from_str::<toml::Value>(
        r#"
[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
acacia-net = { path = "../acacia-net", default-features = false, optional = true }

[target.'cfg(target_arch = "wasm32")'.dependencies]
acacia-net = { path = "../acacia-net", default-features = false, optional = true }
"#,
    )
    .unwrap();
    let dependencies =
        read_cargo_dependencies(Path::new("crates/acacia-runtime/Cargo.toml"), &manifest).unwrap();
    let net = dependencies.get("acacia-net").unwrap();

    assert!(net.optional);
    assert!(!net.default_features);
    assert_eq!(
        net.path.as_deref(),
        Some(Path::new("crates/acacia-runtime/../acacia-net/Cargo.toml"))
    );
}

#[test]
fn optional_build_dependencies_are_declared_but_stay_out_of_the_target_graph() {
    // Mirrors how acacia-editor-app gates its optional pack-time shader
    // tool: an optional [build-dependencies] entry (and a target-scoped
    // one) must be visible to the feature-entry declaration check, yet
    // must never enter the target dependency graph the ownership contracts
    // police.
    let manifest = toml::from_str::<toml::Value>(
        r#"
[build-dependencies]
acacia-shader-aot = { path = "../acacia-shader-aot", optional = true }

[target.'cfg(unix)'.build-dependencies]
acacia-host-tool = { path = "../acacia-host-tool", optional = true }
"#,
    )
    .unwrap();
    let path = Path::new("crates/acacia-editor-app/Cargo.toml");

    let build_dependencies = read_cargo_build_dependencies(path, &manifest).unwrap();
    let aot = build_dependencies.get("acacia-shader-aot").unwrap();
    assert!(aot.optional);
    assert_eq!(
        aot.path.as_deref(),
        Some(Path::new(
            "crates/acacia-editor-app/../acacia-shader-aot/Cargo.toml"
        ))
    );
    assert!(
        build_dependencies.contains_key("acacia-host-tool"),
        "target-scoped [target.*.build-dependencies] must be read too"
    );

    // The build-tool table must not leak into the target graph.
    assert!(
        read_cargo_dependencies(path, &manifest).unwrap().is_empty(),
        "build-dependencies must not appear in the target dependency graph"
    );

    // The lookup a `dep:` feature entry resolves through sees the optional
    // build tool, while the runtime dependency map does not.
    let info = CargoManifestInfo {
        features: BTreeMap::new(),
        dependencies: read_cargo_dependencies(path, &manifest).unwrap(),
        build_dependencies,
        dev_dependencies: BTreeMap::new(),
    };
    assert!(
        info.dependencies
            .get("acacia-shader-aot")
            .or_else(|| info.build_dependencies.get("acacia-shader-aot"))
            .is_some()
    );
    assert!(!info.dependencies.contains_key("acacia-shader-aot"));
}

#[test]
fn dependency_edge_features_are_read_and_unioned_across_target_tables() {
    // Inline `features = [...]`, the string short form and a plain path dep
    // (no edge features), and the acacia-runtime shape where one optional
    // dependency carries different features in two target tables — cargo
    // unifies those, so the manifest model must union them.
    let manifest = toml::from_str::<toml::Value>(
        r#"
[dependencies]
acacia-loader = { path = "../acacia-loader", features = ["lz4", "zstd"] }
acacia-core = { path = "../acacia-core" }
serde = "1"

[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
acacia-net = { path = "../acacia-net", features = ["ffi-quic"], optional = true }

[target.'cfg(target_arch = "wasm32")'.dependencies]
acacia-net = { path = "../acacia-net", features = ["script-bridge"], optional = true }
"#,
    )
    .unwrap();
    let dependencies =
        read_cargo_dependencies(Path::new("crates/acacia/Cargo.toml"), &manifest).unwrap();

    assert_eq!(
        dependencies.get("acacia-loader").unwrap().features,
        vec!["lz4".to_string(), "zstd".to_string()]
    );
    assert!(dependencies.get("acacia-core").unwrap().features.is_empty());
    assert!(dependencies.get("serde").unwrap().features.is_empty());

    let net_features = dependencies
        .get("acacia-net")
        .unwrap()
        .features
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    assert_eq!(
        net_features,
        BTreeSet::from(["ffi-quic".to_string(), "script-bridge".to_string()]),
        "features must union across target dependency tables"
    );
}
