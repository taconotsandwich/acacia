use super::*;
use crate::native_plugins::shared_build;
use crate::toolchain_test_support::{check, plugin};

#[test]
fn importer_uses_engine_toolchain() {
    let cache = tempfile::tempdir().unwrap();
    let build_dir = shared_build::select(cache.path(), &"a".repeat(64), None, &|| false).unwrap();
    check(|root| {
        importer_command(
            root.parent().unwrap(),
            &plugin(root).declared,
            "x86_64-unknown-linux-gnu",
            &root.join("target"),
            &build_dir,
            HostPluginRole::Client,
        )
        .unwrap()
    });
}

#[test]
fn host_plugin_builds_in_the_shared_build_directory() {
    let cache = tempfile::tempdir().unwrap();
    let build_dir = shared_build::select(cache.path(), &"b".repeat(64), None, &|| false).unwrap();
    let root = tempfile::tempdir().unwrap();
    let command = importer_command(
        root.path(),
        &plugin(root.path()).declared,
        "x86_64-unknown-linux-gnu",
        &root.path().join("target"),
        &build_dir,
        HostPluginRole::Client,
    )
    .unwrap();
    let named = command
        .get_envs()
        .find(|(name, _)| *name == "CARGO_BUILD_BUILD_DIR")
        .and_then(|(_, value)| value);
    assert_eq!(named, Some(build_dir.path().as_os_str()));
}
