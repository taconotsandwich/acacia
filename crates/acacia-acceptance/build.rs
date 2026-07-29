fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_ENV");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_environment = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    match (target_os.as_str(), target_environment.as_str()) {
        ("linux", _) => {
            println!("cargo:rustc-link-arg-tests=-Wl,--export-dynamic");
        }
        ("windows", "gnu") => {
            println!("cargo:rustc-link-arg-tests=-Wl,--export-all-symbols");
        }
        ("windows", "msvc") => {
            println!("cargo:rustc-link-arg-tests=/EXPORT:acacia_ffi_main_program_marker");
        }
        _ => {}
    }
}
