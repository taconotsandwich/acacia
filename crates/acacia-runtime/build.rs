// Ensure the runtime binary exports its `acacia_*` extern "C" symbols in the
// dynamic symbol table on Linux. The managed runtime resolves
// `[DllImport("acacia_ffi")]` via `NativeLibrary.GetMainProgramHandle()`, which
// only sees symbols visible to `dlsym(RTLD_DEFAULT, ...)`. By default Linux
// binaries do not export their symbols; managed P/Invoke then fails with
// `EntryPointNotFoundException: Unable to find an entry point named
// 'acacia_*' in shared library 'acacia_ffi'`.
//
// macOS and Windows export differently and do not need this flag.
fn main() {
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-link-arg-bin=acacia-runtime=-Wl,--export-dynamic");
}
