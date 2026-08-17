fn main() {
    #[cfg(feature = "editor-package-acacia-rendering")]
    bake_editor_shader_library();
    rerun_if_changed_recursive(std::path::Path::new("ui"));
    // The dock chrome uses Slint's native DragArea/DropArea for panel
    // drag-and-drop. At Slint 1.16 those are experimental elements, gated behind
    // this env var which the Slint compiler reads at build time. The editor pins
    // slint = "1.16", so the API is stable for this version; revisit on upgrade.
    std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "1");
    let config = slint_build::CompilerConfiguration::new();
    slint_build::compile_with_config("ui/main.slint", config)
        .expect("failed to compile ui/main.slint");
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn bake_editor_shader_library() {
    let enabled_packages = acacia_engine_packages::packages_enabled_by_cargo_features(
        acacia_engine_packages::CargoFeatureContext::EditorShell,
    );
    let registries = acacia_shader_aot::player_shader_registries(&enabled_packages);
    let library = acacia_shader_aot::build_shader_library(
        &registries,
        &[acacia_shader_aot::ShaderBackend::Wgpu],
    )
    .expect("failed to bake the editor wgpu shader library");
    let bytes = library
        .encode()
        .expect("failed to encode the editor wgpu shader library");
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
        .join("editor-shaders.acsl");
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, bytes).expect("failed to write the editor wgpu shader library");
    }
    println!(
        "cargo:rustc-env=ACACIA_EDITOR_SHADER_LIBRARY_PATH={}",
        path.display()
    );
}

fn rerun_if_changed_recursive(path: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", path.display());
    if !path.is_dir() {
        return;
    }
    for entry in std::fs::read_dir(path).expect("ui directory must be readable") {
        let entry = entry.expect("ui directory entry must be readable");
        rerun_if_changed_recursive(&entry.path());
    }
}
