use super::*;
use crate::toolchain_test_support::{check, plugin};
#[test]
fn metadata_uses_engine_toolchain() {
    check(|root| metadata_command(root.parent().unwrap(), &plugin(root).declared).unwrap());
}
#[test]
fn tree_uses_engine_toolchain() {
    check(|root| {
        tree_command(
            root.parent().unwrap(),
            &plugin(root).declared,
            &cargo_metadata::PackageId { repr: "game".into() },
            "x86_64-unknown-linux-gnu",
            RuntimeRole::Client,
            &DIRECT_DEPENDENCIES,
        )
        .unwrap()
    });
}
