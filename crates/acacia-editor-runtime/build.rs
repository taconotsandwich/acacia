// Export `acacia_*` extern "C" symbols, and only those, in the dynamic symbol
// table of this crate's test binaries on Linux. The scripted-play integration
// test boots the managed (CoreCLR) runtime in-process; managed C# resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. Without this the test
// process aborts with `EntryPointNotFoundException`. The shipping host (the
// `acacia` CLI binary) gets the same flag from crates/acacia-cli/build.rs.
//
// macOS and Windows export differently and do not need this flag.
//
// Keyed on `CARGO_CFG_TARGET_OS` (the build *target*), not `cfg!(target_os)`:
// build scripts are compiled for the host, so a `cfg!` check would emit this
// GNU-ld flag for every cross compile from a Linux host.
fn main() {
    // Play refuses a project package this build lacks.
    acacia_engine_packages::emit_compiled_packages(
        acacia_engine_packages::CargoFeatureContext::EditorRuntime,
    );
    #[cfg(feature = "editor-package-acacia-rendering")]
    bake_shader_library();
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic-symbol=acacia_*");
    }
}

// Bake the shader library the play backend embeds in its offscreen player
// assembly. The material and UI GPU pipelines require a `ShaderVariantCache`,
// so Play and the headless `render_frame` route need a baked library exactly
// like the editor shell's viewport does. Its device runs
// the target's native backend or wgpu, whichever the editor was launched on,
// so the library holds both backends' artifacts.
#[cfg(feature = "editor-package-acacia-rendering")]
fn bake_shader_library() {
    let enabled_packages = acacia_engine_packages::packages_enabled_by_cargo_features(
        acacia_engine_packages::CargoFeatureContext::EditorRuntime,
    );
    let registries = acacia_shader_aot::player_shader_registries(&enabled_packages);
    let backends = acacia_shader_aot::ShaderBackend::tool_backends_for_target_os(
        &std::env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS is set"),
    );
    let library = acacia_shader_aot::build_shader_library(&registries, &backends)
        .expect("failed to bake the editor runtime shader library");
    let bytes = library
        .encode()
        .expect("failed to encode the editor runtime shader library");
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
        .join("editor-runtime-shaders.acsl");
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, bytes).expect("failed to write the editor runtime shader library");
    }
    println!(
        "cargo:rustc-env=ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH={}",
        path.display()
    );
}
