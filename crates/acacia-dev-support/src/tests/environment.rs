use super::*;

#[test]
fn only_the_package_environment_of_cargo_run_is_dropped() {
    for name in [
        "CARGO_PKG_NAME",
        "CARGO_PKG_VERSION",
        "CARGO_PKG_RUST_VERSION",
        "CARGO_MANIFEST_DIR",
        "CARGO_MANIFEST_PATH",
        "CARGO_MANIFEST_LINKS",
        "CARGO",
        "OUT_DIR",
    ] {
        assert!(is_cargo_package_variable(name), "{name} must be dropped");
    }
    for name in [
        "CARGO_HOME",
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_JOBS",
        "CARGO_PKG",
        "CARGO_MANIFEST",
        "RUSTUP_TOOLCHAIN",
        "DYLD_FALLBACK_LIBRARY_PATH",
    ] {
        assert!(!is_cargo_package_variable(name), "{name} must stay");
    }
}
