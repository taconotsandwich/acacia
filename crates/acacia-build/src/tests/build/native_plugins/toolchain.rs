use super::*;
use crate::toolchain_test_support::{check, plugin};
#[test]
fn native_plugin_uses_engine_toolchain() {
    check(|root| {
        plugin_command(
            &crate::toolchain_test_support::context(root),
            root,
            &plugin(root),
            "x86_64-unknown-linux-gnu",
        )
        .unwrap()
    });
}
