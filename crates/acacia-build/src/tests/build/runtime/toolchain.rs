use super::*;
use crate::toolchain_test_support::check;
#[test]
fn runtime_uses_engine_toolchain() {
    check(|root| {
        runtime_command(
            &crate::toolchain_test_support::context(root),
            root,
            "x86_64-unknown-linux-gnu",
            &root.join("target"),
            true,
            None,
            &PackedNodeCapabilities::default(),
        )
        .unwrap()
        .0
    });
}
