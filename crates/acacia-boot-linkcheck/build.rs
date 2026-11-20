fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return;
    }
    // These are called by the external host. Rust calls from _start alone
    // do not retain their ABI symbols when release LTO inlines the calls.
    for symbol in [
        "acacia_host_init",
        "acacia_host_tick",
        "acacia_host_shutdown",
        "acacia_host_exit_code",
    ] {
        println!("cargo:rustc-link-arg-bin=acacia-runtime-linkcheck=--undefined={symbol}");
    }
}
