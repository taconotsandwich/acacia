fn main() {
    #[cfg(all(feature = "graph", feature = "shell"))]
    acacia_editor_build::compile_package_editor_assets("acacia-animation3d", "editor-assets");
    // The integration tests mount the shell, whose managed editor windows call
    // back into the in-process FFI surface through `[DllImport("acacia_ffi")]`,
    // which the managed runtime resolves with `dlsym(RTLD_DEFAULT, ...)`. Linux
    // test binaries do not export their symbols by default, so export the
    // `acacia_*` ones. Keyed on the build target, not `cfg!`, since build
    // scripts are compiled for the host.
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic-symbol=acacia_*");
    }
}
