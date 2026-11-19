#[test]
fn player_and_managed_surfaces_do_not_depend_on_graph_authoring() {
    for (name, manifest) in [
        (
            "acacia-runtime",
            include_str!("../../../acacia-runtime/Cargo.toml"),
        ),
        (
            "acacia-script-cs",
            include_str!("../../../acacia-script-cs/Cargo.toml"),
        ),
        (
            "acacia-script-rs",
            include_str!("../../../acacia-script-rs/Cargo.toml"),
        ),
        (
            "acacia-scripting-core",
            include_str!("../../../acacia-scripting-core/Cargo.toml"),
        ),
        (
            "acacia-scripting-ffi",
            include_str!("../../../acacia-scripting-ffi/Cargo.toml"),
        ),
    ] {
        // A test build may author what it runs. Dev dependencies never reach a player or a
        // managed surface, so they do not cross this boundary.
        let mut in_dev_dependencies = false;
        let has_authoring_dependency = manifest.lines().any(|line| {
            let line = line.trim_start();
            if line.starts_with('[') {
                in_dev_dependencies = line.contains("dev-dependencies");
            }
            !in_dev_dependencies
                && line.starts_with("acacia-graph =")
                && line.contains("../acacia-graph")
        });
        assert!(
            !has_authoring_dependency,
            "{name} must not depend on graph authoring"
        );
    }

    let ui_api = include_str!("../../../acacia-bindgen/api/ui.toml");
    assert!(!ui_api.contains("Acacia.Engine.Graph"));
    assert!(!ui_api.contains("GraphDocument"));
}
