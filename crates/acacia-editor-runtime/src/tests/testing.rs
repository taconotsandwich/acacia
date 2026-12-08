use acacia_script_rs::ScriptCtx;
use acacia_test::{
    TestResult, TestStatus, acacia_test,
    native::{ScriptTest, TestContext, TestStep},
};

use super::*;
use acacia_test::ProjectTestWorker;

#[path = "testing/session.rs"]
mod session_tests;

#[test]
fn preflight_gates_input_requirement_to_non_editor_hosts_with_package() {
    let root = tempfile::tempdir().unwrap();
    crate::test_support::write_test_manifest(root.path(), &["acacia-input"], "");
    let app_options = acacia_test::TestOptions {
        host: acacia_test::TestHost::App,
        requires: vec!["input".to_string()],
        ..Default::default()
    };
    super::preflight(root.path(), &app_options, &["acacia-input"]).unwrap();

    std::fs::create_dir_all(root.path().join("fixture")).unwrap();
    crate::test_support::write_test_manifest(&root.path().join("fixture"), &[], "");
    let editor_options = acacia_test::TestOptions {
        host: acacia_test::TestHost::Editor,
        fixture: "fixture".to_string(),
        requires: vec!["input".to_string()],
        ..Default::default()
    };
    let error = super::preflight(root.path(), &editor_options, &["acacia-input"]).unwrap_err();
    assert_eq!(error.kind, acacia_test::FailureKind::Capability);
}
