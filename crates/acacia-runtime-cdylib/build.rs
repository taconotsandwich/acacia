fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        // An install ships the test build of this library in its managed
        // directory, `lib/dotnet`, and the shared libraries it loads in `lib`:
        // the run path `Bundle::test_runtime_rpath` names for a prefix tree.
        println!("cargo:rustc-cdylib-link-arg=-Wl,-rpath,$ORIGIN/..");
    }
}
