fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS");
    if target_os.as_deref() == Ok("linux") {
        // An install ships the test build of this library in its managed
        // directory, `lib/dotnet`, and the shared libraries it loads in `lib`:
        // the run path `Bundle::test_runtime_rpath` names for a prefix tree.
        println!("cargo:rustc-cdylib-link-arg=-Wl,-rpath,$ORIGIN/..");
    }
    if target_os.as_deref() != Ok("android") {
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
