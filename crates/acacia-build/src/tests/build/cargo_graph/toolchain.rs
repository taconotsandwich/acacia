use super::*;
use crate::toolchain_test_support::check;
#[test]
fn metadata_uses_engine_toolchain() {
    check(|root| {
        cargo_metadata_command(root, Utf8Path::new("generated/Cargo.toml"), "x86_64-unknown-linux-gnu").unwrap()
    });
}
#[test]
fn tree_uses_engine_toolchain() {
    check(|root| tree_command(root, Utf8Path::new("generated/Cargo.toml"), "x86_64-unknown-linux-gnu").unwrap());
}
