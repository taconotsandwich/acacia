// Report the engine packages this build of the import worker is compiled
// with, so it refuses a project that needs one it lacks, and search `../lib`
// beside the installed worker binary on Linux.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=LD_LIBRARY_PATH");
    acacia_engine_packages::emit_compiled_packages(acacia_engine_packages::CargoFeatureContext::Import);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        // Place pinned native prefixes (which carry share/licenses) ahead of any
        // sysroot search directory that earlier dependencies emit.
        if let Some(paths) = std::env::var_os("LD_LIBRARY_PATH") {
            for dir in std::env::split_paths(&paths) {
                if dir.is_absolute()
                    && dir
                        .parent()
                        .is_some_and(|prefix| prefix.join("share/licenses").is_dir())
                {
                    println!("cargo:rustc-link-search=native={}", dir.display());
                }
            }
        }
        println!("cargo:rustc-link-arg-bin=acacia-import-worker=-Wl,-rpath,$ORIGIN/../lib");
    }
}
