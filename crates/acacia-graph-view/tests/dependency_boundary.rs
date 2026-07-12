use std::path::PathBuf;
use std::process::Command;

#[test]
fn runtime_view_manifest_excludes_authoring_and_encoder_crates() {
    let manifest = include_str!("../Cargo.toml");
    for forbidden in [
        "acacia-graph =",
        "acacia-graph-view-build =",
        "toml.workspace",
        "toml_edit",
        "serde.workspace",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "decode-only runtime manifest contains forbidden dependency token {forbidden:?}"
        );
    }
}

#[test]
fn runtime_public_surface_has_no_source_topology_mutation_or_encoding_api() {
    let sources = [
        include_str!("../src/lib.rs"),
        include_str!("../src/model.rs"),
        include_str!("../src/state.rs"),
    ]
    .join("\n");
    for forbidden in [
        "GraphDocument",
        "GraphCommand",
        "GraphTransaction",
        "GraphSource",
        "fn encode",
        "fn serialize",
        "fn create_node",
        "fn connect",
        "fn delete",
    ] {
        assert!(
            !sources.contains(forbidden),
            "runtime public surface contains forbidden authoring token {forbidden:?}"
        );
    }
}

#[test]
fn runtime_graph_feature_tree_contains_view_but_not_authoring_or_encoder() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|crates| crates.parent())
        .expect("workspace root")
        .to_path_buf();
    let output = Command::new(env!("CARGO"))
        .current_dir(workspace)
        .args([
            "tree",
            "-p",
            "acacia-runtime",
            "--no-default-features",
            "--features",
            "acacia-graph",
            "--edges",
            "normal",
            "--prefix",
            "none",
        ])
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).expect("cargo tree is UTF-8");
    let package_names = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect::<Vec<_>>();
    assert!(package_names.contains(&"acacia-graph-view"), "{tree}");
    assert!(!package_names.contains(&"acacia-graph"), "{tree}");
    assert!(
        !package_names.contains(&"acacia-graph-view-build"),
        "{tree}"
    );
    assert!(!package_names.contains(&"acacia-import"), "{tree}");
    assert!(!package_names.contains(&"acacia-editor"), "{tree}");
}

#[test]
fn editor_without_graph_package_excludes_authoring_view_and_encoder() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|crates| crates.parent())
        .expect("workspace root")
        .to_path_buf();
    let output = Command::new(env!("CARGO"))
        .current_dir(workspace)
        .args([
            "tree",
            "-p",
            "acacia-editor",
            "--no-default-features",
            "--edges",
            "normal",
            "--prefix",
            "none",
        ])
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).expect("cargo tree is UTF-8");
    let package_names = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect::<Vec<_>>();
    assert!(package_names.contains(&"acacia-import"), "{tree}");
    assert!(!package_names.contains(&"acacia-graph"), "{tree}");
    assert!(!package_names.contains(&"acacia-graph-view"), "{tree}");
    assert!(
        !package_names.contains(&"acacia-graph-view-build"),
        "{tree}"
    );
}
