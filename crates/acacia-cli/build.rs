// Export the `acacia` binary's `acacia_*` extern "C" symbols, and only those, in
// the dynamic symbol table on Linux, and search `../lib` beside the binary
// when installed in a bundle. The headless editor host (`acacia internal
// editor-host`) boots the managed (CoreCLR) scripting runtime in-process;
// managed C# resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. Without this, Linux
// binaries do not export their symbols and managed P/Invoke fails with
// `EntryPointNotFoundException: Unable to find an entry point named 'acacia_*'
// in shared library 'acacia_ffi'`. Mirrors crates/acacia-runtime/build.rs.
//
// macOS and Windows export differently and do not need this flag.
//
// Keyed on `CARGO_CFG_TARGET_OS` (the build *target*), not `cfg!(target_os)`:
// build scripts are compiled for the host, so a `cfg!` check would emit this
// GNU-ld flag for every cross compile from a Linux host.
fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=LD_LIBRARY_PATH");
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
        println!("cargo:rustc-link-arg-bin=acacia=-Wl,--export-dynamic-symbol=acacia_*");
        println!("cargo:rustc-link-arg-bin=acacia=-Wl,-rpath,$ORIGIN/../lib");
    }
}
