fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => println!("cargo:rustc-link-arg=-Wl,--export-dynamic-symbol=acacia_*"),
        Ok("macos") => println!("cargo:rustc-link-arg=-Wl,-export_dynamic"),
        _ => {}
    }
}
