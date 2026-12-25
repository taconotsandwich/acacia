// Report the engine packages this build of the import worker is compiled
// with, so it refuses a project that needs one it lacks, and search `../lib`
// beside the installed worker binary on Linux.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    acacia_engine_packages::emit_compiled_packages(acacia_engine_packages::CargoFeatureContext::Import);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bin=acacia-import-worker=-Wl,-rpath,$ORIGIN/../lib");
    }
}
