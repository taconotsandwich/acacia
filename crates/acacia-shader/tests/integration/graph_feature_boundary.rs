#[test]
fn graph_authoring_dependency_and_modules_remain_explicitly_gated() {
    let manifest = include_str!("../../Cargo.toml");
    assert!(manifest.contains(r#"authoring = ["dep:naga", "dep:xxhash-rust"]"#));
    assert!(manifest.contains(r#"graph-authoring = ["authoring", "dep:acacia-graph"]"#));
    assert!(manifest.contains(r#"acacia-graph = { path = "../acacia-graph", optional = true }"#));

    let crate_root = include_str!("../../src/lib.rs");
    assert!(
        crate_root
            .matches(r#"#[cfg(feature = "graph-authoring")]"#)
            .count()
            >= 3
    );
}
