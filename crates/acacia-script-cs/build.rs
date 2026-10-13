// The hosting integration tests drive managed code that calls back into the
// in-process FFI surface via `[DllImport("acacia_ffi")]` (e.g.
// `acacia_component_exists`). The managed runtime resolves those through
// `NativeLibrary.GetMainProgramHandle()`, which only sees symbols visible to
// `dlsym(RTLD_DEFAULT, ...)`. On Linux, test binaries do not export their
// symbols by default, so the callback fails with
// `EntryPointNotFoundException: Unable to find an entry point named 'acacia_*'
// in shared library 'acacia_ffi'`. Mirror `acacia-runtime/build.rs` and export
// the `acacia_*` symbols from our test binaries. macOS and Windows export
// differently and do not need this flag.
//
// Keyed on `CARGO_CFG_TARGET_OS` (the build *target*), not `cfg!(target_os)`:
// build scripts are compiled for the host, so a `cfg!` check would emit this
// GNU-ld flag for every cross compile from a Linux host.
fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic-symbol=acacia_*");
    }
}
