#[cfg(feature = "acacia-rendering")]
#[path = "package_shaders.rs"]
mod package_shaders;

fn main() {
    #[cfg(feature = "acacia-rendering")]
    bake_editor_shader_library();
}

// The viewports and the play backend render on the device the editor
// presents with, which runs the target's native backend or wgpu, whichever
// the editor was launched on, so the library holds both backends' artifacts.
#[cfg(feature = "acacia-rendering")]
fn bake_editor_shader_library() {
    let enabled_packages = acacia_engine_packages::packages_enabled_by_cargo_features(
        acacia_engine_packages::CargoFeatureContext::EditorShaders,
    );
    let mut registry = acacia_shader_groups::ShaderRegistry::default();
    package_shaders::register(&mut registry);
    let registries =
        acacia_shader_aot::player_shader_registries(&registry.groups, &enabled_packages);
    let backends = acacia_shader_aot::ShaderBackend::tool_backends_for_target_os(
        &std::env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS is set"),
    );
    let library = acacia_shader_aot::build_shader_library(&registries, &backends)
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
