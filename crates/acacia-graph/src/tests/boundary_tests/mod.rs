#[test]
fn authoring_core_has_no_runtime_editor_or_import_dependency() {
    let manifest = include_str!("../../../Cargo.toml");
    for dependency in [
        "acacia-runtime",
        "acacia-scripting",
        "acacia-bindgen",
        "acacia-editor",
        "acacia-import",
        "acacia-ui",
    ] {
        assert!(
            !manifest.contains(dependency),
            "acacia-graph core must remain renderer/editor/runtime neutral; found {dependency}"
        );
    }
}
