// Export `acacia_*` extern "C" symbols in the dynamic symbol table of this
// crate's test binaries on Linux. The scripted-play integration test boots the
// managed (CoreCLR) runtime in-process; managed C# resolves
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
    #[cfg(feature = "editor-package-acacia-render")]
    bake_shader_library();
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic");
    }
}

// Bake the wgpu shader library the render-capable play backend embeds in its
// offscreen render app (`build_render_app`). The material and UI GPU pipelines
// require a `ShaderVariantCache`, so the headless `render_frame` route needs a
// baked library exactly like the editor shell's viewport does. The enabled
// package set mirrors `acacia-editor-shell/build.rs`.
#[cfg(feature = "editor-package-acacia-render")]
fn bake_shader_library() {
    let enabled_packages = [
        ("acacia-render", true),
        (
            "acacia-render2d",
            cfg!(feature = "editor-package-acacia-render2d"),
        ),
        (
            "acacia-tilemap",
            cfg!(feature = "editor-package-acacia-tilemap"),
        ),
        (
            "acacia-light2d",
            cfg!(feature = "editor-package-acacia-light2d"),
        ),
        (
            "acacia-render3d",
            cfg!(feature = "editor-package-acacia-render3d"),
        ),
        (
            "acacia-terrain",
            cfg!(feature = "editor-package-acacia-terrain"),
        ),
        ("acacia-ui", cfg!(feature = "editor-package-acacia-ui")),
        (
            "acacia-particles2d",
            cfg!(feature = "editor-package-acacia-particles2d"),
        ),
        (
            "acacia-particles3d",
            cfg!(feature = "editor-package-acacia-particles3d"),
        ),
    ]
    .into_iter()
    .filter_map(|(package, enabled)| enabled.then_some(package))
    .collect::<Vec<_>>();
    let registries = acacia_shader_aot::player_shader_registries(&enabled_packages);
    let library = acacia_shader_aot::build_shader_library(
        &registries,
        &[acacia_shader_aot::ShaderBackend::Wgpu],
    )
    .expect("failed to bake the editor runtime wgpu shader library");
    let bytes = library
        .encode()
        .expect("failed to encode the editor runtime wgpu shader library");
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
        .join("editor-runtime-shaders.acsl");
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, bytes)
            .expect("failed to write the editor runtime wgpu shader library");
    }
    println!(
        "cargo:rustc-env=ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH={}",
        path.display()
    );
}
