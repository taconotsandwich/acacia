use super::*;
use crate::toolchain_test_support::{check, plugin};
#[test]
fn importer_uses_engine_toolchain() {
    check(|root| {
        importer_command(
            root.parent().unwrap(),
            &plugin(root).declared,
            "x86_64-unknown-linux-gnu",
            &root.join("target"),
            HostPluginRole::Client,
        )
        .unwrap()
    });
}
