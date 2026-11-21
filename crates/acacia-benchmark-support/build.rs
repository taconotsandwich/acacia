fn main() {
    println!("cargo:rerun-if-changed=src/callgrind.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        cc::Build::new()
            .file("src/callgrind.c")
            .compile("acacia_callgrind");
    }
}
