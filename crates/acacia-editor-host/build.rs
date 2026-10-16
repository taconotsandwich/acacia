fn main() {
    #[cfg(feature = "editor-package-acacia-rendering")]
    bake_editor_shader_library();
}

// The viewports render on the device the editor presents with, which runs the
// target's native backend, so the library holds that backend's artifacts.
#[cfg(feature = "editor-package-acacia-rendering")]
fn bake_editor_shader_library() {
    let enabled_packages = acacia_engine_packages::packages_enabled_by_cargo_features(
        acacia_engine_packages::CargoFeatureContext::EditorApp,
    );
    let registries = acacia_shader_aot::player_shader_registries(&enabled_packages);
    let backend = acacia_shader_aot::ShaderBackend::native_for_target_os(
        &std::env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS is set"),
    );
    let library = acacia_shader_aot::build_shader_library(&registries, &[backend])
        .expect("failed to bake the editor shader library");
    let bytes = library
        .encode()
        .expect("failed to encode the editor shader library");
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
        .join("editor-shaders.acsl");
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, bytes).expect("failed to write the editor shader library");
    }
    println!(
        "cargo:rustc-env=ACACIA_EDITOR_SHADER_LIBRARY_PATH={}",
        path.display()
    );
}
