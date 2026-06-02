// The hosting integration tests drive managed code that calls back into the
// in-process FFI surface via `[DllImport("acacia_ffi")]` (e.g.
// `acacia_component_exists`). The managed runtime resolves those through
// `NativeLibrary.GetMainProgramHandle()`, which only sees symbols visible to
// `dlsym(RTLD_DEFAULT, ...)`. On Linux, test binaries do not export their
// symbols by default, so the callback fails with
// `EntryPointNotFoundException: Unable to find an entry point named 'acacia_*'
// in shared library 'acacia_ffi'`. Mirror `acacia-runtime/build.rs` and export
// the dynamic symbol table for our test binaries. macOS and Windows export
// differently and do not need this flag.
fn main() {
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic");
}
