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

#[test]
fn release_crate_plugins_build_for_the_host_and_windows() {
    assert!(release_host_builds_for(
        TargetPlatform::detect_host(),
        RuntimeRole::Client
    ));
    assert!(release_host_builds_for(TargetPlatform::Windows, RuntimeRole::Client));
    assert!(!release_host_builds_for(TargetPlatform::Android, RuntimeRole::Client));
    assert!(!release_host_builds_for(TargetPlatform::Ios, RuntimeRole::Client));
}
