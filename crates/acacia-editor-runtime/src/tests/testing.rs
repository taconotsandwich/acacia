use acacia_script_host::ctx::ScriptCtx;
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

#[cfg(not(feature = "editor-project-tests"))]
#[test]
fn editor_host_is_rejected_without_editor_project_tests_feature() {
    let root = tempfile::tempdir().unwrap();
    crate::test_support::write_test_manifest(root.path(), &["acacia-script-rs"], "");
    let mut backend = RuntimePlayBackend::new(&[]);
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: root.path().to_owned(),
            id: "unused".into(),
            options: Box::new(TestOptions {
                host: TestHost::Editor,
                fixture: "fixture".into(),
                ..Default::default()
            }),
            artifact_root: root.path().join("artifacts"),
            user_root: root.path().join("user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap();
    let TestSessionResponse::Rejected { failure } = response else {
        panic!("expected capability rejection for TestHost::Editor");
    };
    assert_eq!(failure.kind, FailureKind::Capability);
    assert!(failure.message.contains("editor-project-tests"), "{}", failure.message);
}
