#[test]
fn manifest_has_no_render_window_input_or_gpu_runtime_dependencies() {
    let manifest = include_str!("../../../Cargo.toml");
    for dependency in [
        "acacia-render",
        "acacia-gpu",
        "acacia-input",
        "acacia-window",
        "acacia-ui-paint",
    ] {
        assert!(
            !manifest.contains(dependency),
            "acacia-ui-core must stay neutral; found dependency marker {dependency}"
        );
    }
}
