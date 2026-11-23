// Report the engine packages this build of the import worker is compiled
// with, so it refuses a project that needs one it lacks.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    acacia_engine_packages::emit_compiled_packages(
        acacia_engine_packages::CargoFeatureContext::Import,
    );
}
