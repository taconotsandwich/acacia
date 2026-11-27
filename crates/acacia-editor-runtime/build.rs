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
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic-symbol=acacia_*");
    }
}
