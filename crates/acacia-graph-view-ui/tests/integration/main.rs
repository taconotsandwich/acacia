use std::path::PathBuf;
use std::process::Command;

#[test]
fn ui_projection_manifest_excludes_authoring_encoder_and_scripting_crates() {
    let manifest = include_str!("../../Cargo.toml");
    for forbidden in [
        "acacia-graph =",
        "acacia-graph-view-build",
        "acacia-editor",
        "acacia-import",
        "acacia-scripting",
        "acacia-scripting-ffi",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "runtime UI manifest contains forbidden dependency token {forbidden:?}"
        );
    }
}

#[test]
fn runtime_graph_tree_contains_ui_but_not_graph_authoring_or_encoder() {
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
    assert!(package_names.contains(&"acacia-graph-view-ui"), "{tree}");
    assert!(!package_names.contains(&"acacia-graph"), "{tree}");
    assert!(
        !package_names.contains(&"acacia-graph-view-build"),
        "{tree}"
    );
    assert!(!package_names.contains(&"acacia-import"), "{tree}");
    assert!(!package_names.contains(&"acacia-editor"), "{tree}");
}
