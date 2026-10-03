use std::path::Path;

use super::{parse_suite_identities, CargoTestTarget, HostArtifactTree, LibtestSuite};

fn tree() -> HostArtifactTree<'static> {
    HostArtifactTree {
        root: Path::new("."),
        target_dir: Path::new("./target"),
    }
}

#[test]
fn custom_lib_runner_qualifies_only_its_declared_suite() {
    let requirement = LibtestSuite::new("acacia-editor-cdylib", CargoTestTarget::Lib)
        .with_lib_runner(Some("acacia_editor"));

    let matching = parse_suite_identities(
        "Running unittests src/lib.rs (target/debug/deps/acacia_editor-deadbeefdeadbeef)",
        std::slice::from_ref(&requirement),
        tree(),
    )
    .expect("declared custom lib runner should qualify");
    assert_eq!(matching, ["acacia-editor-cdylib:lib"]);

    let unexpected = parse_suite_identities(
        "Running unittests src/lib.rs (target/debug/deps/acacia_wrong-deadbeefdeadbeef)",
        &[requirement],
        tree(),
    )
    .expect("wrong custom lib runner should remain observable");
    assert_eq!(unexpected, ["<unexpected:acacia_wrong>:lib"]);
}

#[test]
fn only_executables_in_the_host_tree_qualify() {
    let requirement = LibtestSuite::new("fixture", CargoTestTarget::Lib);
    for executable in [
        "target/aarch64-apple-darwin/debug/deps/fixture-deadbeefdeadbeef",
        "target/release/deps/fixture-deadbeefdeadbeef",
        "/tmp/fixture-deadbeefdeadbeef",
    ] {
        let error = parse_suite_identities(
            &format!("Running unittests src/lib.rs ({executable})"),
            std::slice::from_ref(&requirement),
            tree(),
        )
        .expect_err("a test executable outside the host tree must not qualify");
        assert!(
            error
                .to_string()
                .contains("was not built for the host in ./target/debug/deps"),
            "{error}"
        );
    }
}
