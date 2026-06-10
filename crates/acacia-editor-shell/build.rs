fn main() {
    // The dock chrome uses Slint's native DragArea/DropArea for panel
    // drag-and-drop. At Slint 1.16 those are experimental elements, gated behind
    // this env var which the Slint compiler reads at build time. The editor pins
    // slint = "1.16", so the API is stable for this version; revisit on upgrade.
    std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "1");
    let config = slint_build::CompilerConfiguration::new();
    slint_build::compile_with_config("ui/main.slint", config)
        .expect("failed to compile ui/main.slint");
}
