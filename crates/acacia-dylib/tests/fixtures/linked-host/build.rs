// The same exports the engine's generated hosts keep in their dynamic symbol
// table, or on Windows their export table. On Windows they also keep the
// linked plugins' entries, which GNU ld's `--gc-sections` would drop.
fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_ENV");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => println!("cargo:rustc-link-arg=-Wl,--export-dynamic"),
        Ok("macos") => println!("cargo:rustc-link-arg=-Wl,-export_dynamic"),
        Ok("windows") if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") => {
            for name in [
                "linked_plugin_a_value",
                "linked_plugin_a_fail",
                "linked_plugin_b_value",
                "linked_plugin_b_add",
            ] {
                println!("cargo:rustc-link-arg=/EXPORT:{name}");
            }
        }
        Ok("windows") => {
            println!("cargo:rustc-link-arg=-Wl,--export-all-symbols");
            println!("cargo:rustc-link-arg=-Wl,--no-gc-sections");
        }
        _ => {}
    }
}
