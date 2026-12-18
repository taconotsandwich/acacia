use super::*;
use crate::toolchain_test_support::check;
#[test]
fn probe_uses_engine_toolchain() {
    check(|root| {
        metadata_command(
            root,
            &root.join("../probe"),
            "x86_64-unknown-linux-gnu",
            RuntimeRole::Client,
        )
        .unwrap()
    });
}
