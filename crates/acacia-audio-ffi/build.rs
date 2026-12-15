// Export `acacia_*` symbols from test, bench and example binaries on Linux so
// CoreCLR P/Invoke (`NativeLibrary.GetMainProgramHandle()`) resolves them from
// the live executable. Keyed on `CARGO_CFG_TARGET_OS` (build target, not host).
fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic-symbol=acacia_*");
        println!("cargo:rustc-link-arg-benches=-Wl,--export-dynamic-symbol=acacia_*");
        println!("cargo:rustc-link-arg-examples=-Wl,--export-dynamic-symbol=acacia_*");
    }
}
