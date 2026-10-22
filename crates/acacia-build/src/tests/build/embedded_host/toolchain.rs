use super::*;
use crate::toolchain_test_support::check;
#[test]
fn embedded_host_uses_engine_toolchain() {
    check(|root| {
        host_command(
            &crate::toolchain_test_support::context(root),
            root,
            &root.join("../host"),
            &root.join("target"),
            true,
            None,
        )
        .unwrap()
    });
}
