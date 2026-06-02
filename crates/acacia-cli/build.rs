// Export the `acacia` binary's `acacia_*` extern "C" symbols in the dynamic
// symbol table on Linux. The `acacia editor` headless play backend boots the
// managed (CoreCLR) scripting runtime in-process; managed C# resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. Without this, Linux
// binaries do not export their symbols and managed P/Invoke fails with
// `EntryPointNotFoundException: Unable to find an entry point named 'acacia_*'
// in shared library 'acacia_ffi'`. Mirrors crates/acacia-runtime/build.rs.
//
// macOS and Windows export differently and do not need this flag.
fn main() {
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-link-arg-bin=acacia=-Wl,--export-dynamic");
}
