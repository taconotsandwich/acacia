// Export `acacia_*` extern "C" symbols in the dynamic symbol table of this
// crate's test binaries on Linux so CoreCLR `[DllImport("acacia_ffi")]` calls
// resolve via `dlsym(RTLD_DEFAULT, ...)` when hosted in-process.
fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic-symbol=acacia_*");
    }
}
