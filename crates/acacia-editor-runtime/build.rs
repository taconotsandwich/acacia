// Export `acacia_*` extern "C" symbols in the dynamic symbol table of this
// crate's test binaries on Linux. The scripted-play integration test boots the
// managed (CoreCLR) runtime in-process; managed C# resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. Without this the test
// process aborts with `EntryPointNotFoundException`. The shipping host (the
// `acacia` CLI binary) gets the same flag from crates/acacia-cli/build.rs.
//
// macOS and Windows export differently and do not need this flag.
fn main() {
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic");
}
