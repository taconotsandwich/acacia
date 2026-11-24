fn main() {
    println!("cargo:rerun-if-changed=src/callgrind.c");
    // The shim includes valgrind/callgrind.h, so only instruction-count
    // builds, which turn on the callgrind feature, compile it.
    #[cfg(feature = "callgrind")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        cc::Build::new()
            .file("src/callgrind.c")
            .compile("acacia_callgrind");
    }
}
