// Keep this executable's exports in its dynamic symbol table, for managed imports
// that resolve against it. Linux exports every symbol, not only `acacia_*`: a
// project crate linked into its Play image names its own exports.
fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_ENV");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => println!("cargo:rustc-link-arg=-Wl,--export-dynamic"),
        Ok("macos") => println!("cargo:rustc-link-arg=-Wl,-export_dynamic"),
        Ok("windows") if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") => {
            // PE section collection otherwise drops project script and data records.
            println!("cargo:rustc-link-arg=-Wl,--no-gc-sections");
        }
        _ => {}
    }
}
