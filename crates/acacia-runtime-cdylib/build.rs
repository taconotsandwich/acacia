fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }

    // Cargo does not propagate a dependency build script's link arguments to
    // this final cdylib link, so preserve the runtime's ordered Android C++
    // support group after moving the link product into this wrapper package.
    for arg in [
        "-Wl,--start-group",
        "-lc++_static",
        "-lc++abi",
        "-lunwind",
        "-Wl,--end-group",
    ] {
        println!("cargo:rustc-link-arg={arg}");
    }
}
