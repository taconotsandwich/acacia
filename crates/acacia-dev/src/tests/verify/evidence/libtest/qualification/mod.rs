use super::{parse_suite_identities, CargoTestTarget, LibtestSuite};

#[test]
fn custom_lib_runner_qualifies_only_its_declared_suite() {
    let requirement = LibtestSuite::new("acacia-editor-cdylib", CargoTestTarget::Lib)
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
