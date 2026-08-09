fn main() {
    #[cfg(feature = "editor-package-acacia-rendering")]
    bake_editor_shader_library();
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
