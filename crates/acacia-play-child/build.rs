// Keep this executable's exports in its dynamic symbol table, for managed imports
// that resolve against it. Linux exports every symbol, not only `acacia_*`: a
// project crate linked into its Play image names its own exports.
fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => println!("cargo:rustc-link-arg=-Wl,--export-dynamic"),
        Ok("macos") => println!("cargo:rustc-link-arg=-Wl,-export_dynamic"),
        _ => {}
    }
}
