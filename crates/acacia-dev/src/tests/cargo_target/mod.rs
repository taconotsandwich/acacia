use super::*;

#[test]
fn the_target_folder_is_configured_relative_to_the_root_or_absolute() {
    let root = Path::new("/workspace");
    assert_eq!(
        configured_target_dir(root, None),
        Path::new("/workspace/target")
    );
    assert_eq!(
        configured_target_dir(root, Some(OsStr::new("shared"))),
        Path::new("/workspace/shared")
    );
    assert_eq!(
        configured_target_dir(root, Some(OsStr::new("/cache/target"))),
        Path::new("/cache/target")
    );
}

#[test]
fn only_host_test_executables_sit_in_the_host_deps_folder() {
    let tree = HostArtifactTree {
        root: Path::new("/workspace"),
        target_dir: Path::new("/workspace/target"),
    };
    for announced in [
        "target/debug/deps/fixture-0123456789abcdef",
        "/workspace/target/debug/deps/fixture-0123456789abcdef",
        "target\\debug\\deps\\fixture-0123456789abcdef.exe",
    ] {
        assert!(tree.holds(announced), "{announced}");
    }
    for announced in [
        "target/aarch64-apple-darwin/debug/deps/fixture-0123456789abcdef",
        "target/x86_64-unknown-linux-gnu/debug/deps/fixture-0123456789abcdef",
        "target/release/deps/fixture-0123456789abcdef",
        "target/debug/fixture",
        "elsewhere/debug/deps/fixture-0123456789abcdef",
        "/tmp/fixture-0123456789abcdef",
    ] {
        assert!(!tree.holds(announced), "{announced}");
    }
}

#[test]
fn rustc_must_build_for_the_verifier_host() {
    let output = "rustc 1.94.1\nbinary: rustc\nhost: aarch64-apple-darwin\nrelease: 1.94.1\n";
    assert_eq!(
        rustc_host_mismatch(output, Some("aarch64-apple-darwin")),
        None
    );
    for (output, verifier_host) in [
        (output, Some("x86_64-unknown-linux-gnu")),
        (output, None),
        (
            "rustc 1.94.1\nrelease: 1.94.1\n",
            Some("aarch64-apple-darwin"),
        ),
    ] {
        let error = rustc_host_mismatch(output, verifier_host).unwrap();
        assert!(
            error.contains("test steps build for rustc's host"),
            "{error}"
        );
    }
}
