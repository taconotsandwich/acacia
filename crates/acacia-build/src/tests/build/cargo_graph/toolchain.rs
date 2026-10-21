use super::*;
use crate::toolchain_test_support::{check, plugin};
#[test]
fn metadata_uses_engine_toolchain() {
    check(|root| {
        cargo_metadata_command(
            root,
            Utf8Path::new("generated/Cargo.toml"),
            "x86_64-unknown-linux-gnu",
        )
        .unwrap()
    });
}
#[test]
fn plugin_metadata_uses_engine_toolchain() {
    check(|root| {
        plugin_metadata_command(
            root,
            Utf8Path::new("scripts"),
            &plugin(root).cargo_manifest,
            &Default::default(),
            "x86_64-unknown-linux-gnu",
            false,
        )
        .unwrap()
    });
}
#[test]
fn tree_uses_engine_toolchain() {
    check(|root| {
        tree_command(
            root,
            Utf8Path::new("generated/Cargo.toml"),
            "x86_64-unknown-linux-gnu",
        )
        .unwrap()
    });
}
