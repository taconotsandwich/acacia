use super::{parse_suite_identities, require_passed_statuses, CargoTestTarget, LibtestSuite};

#[test]
fn custom_lib_runner_qualifies_only_its_declared_suite() {
    let requirement = LibtestSuite::new("acacia-editor-cdylib", CargoTestTarget::Lib, Vec::new())
        .with_lib_runner(Some("acacia_editor"));

    let matching = parse_suite_identities(
        "Running unittests src/lib.rs (target/debug/deps/acacia_editor-deadbeefdeadbeef)",
        std::slice::from_ref(&requirement),
    )
    .expect("declared custom lib runner should qualify");
    assert_eq!(matching, ["acacia-editor-cdylib:lib"]);

    let unexpected = parse_suite_identities(
        "Running unittests src/lib.rs (target/debug/deps/acacia_wrong-deadbeefdeadbeef)",
        &[requirement],
    )
    .expect("wrong custom lib runner should remain observable");
    assert_eq!(unexpected, ["<unexpected:acacia_wrong>:lib"]);
}

#[test]
fn renamed_required_test_suggests_its_original_name() {
    let discovered = ["module::original_behavior", "completely_different", "z"];
    let error = require_passed_statuses("module::renamed_behavior", &[], discovered.into_iter())
        .expect_err("renamed required test should be missing");
    let message = error.to_string();

    assert!(
        message.contains("nearest discovered names: `module::original_behavior`"),
        "unexpected diagnostic: {error}"
    );
}
