use super::*;
use acacia_script_host::ctx::ScriptCtx;
use acacia_test::{
    acacia_test,
    native::{ScriptTest, TestContext, TestStep},
};
use serde_json::Value;

#[acacia_test]
#[derive(Default)]
struct AuthoringCase {
    original: Option<Value>,
    id: String,
}

impl ScriptTest for AuthoringCase {
    fn resume(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        if let Some(original) = &self.original {
            acacia_test::engine::editor_route(test, api::EDITOR_SESSION_UNDO_UNDO, json!({}))?;
            let node = acacia_test::engine::editor_route(
                test,
                api::EDITOR_SESSION_WORLD_NODES_GET_NODE,
                json!({"node":self.id}),
            )?;
            if node["name"] != *original {
                return Err(TestFailure::assertion("authoring undo did not restore the fixture"));
            }
            return Ok(TestStep::Complete);
        }
        let nodes = acacia_test::engine::editor_route(test, api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES, json!({}))?;
        self.id = nodes[0]["node"].as_str().unwrap().to_owned();
        self.original = Some(nodes[0]["name"].clone());
        acacia_test::engine::editor_route(
            test,
            api::EDITOR_SESSION_WORLD_NODES_RENAME,
            json!({"node":self.id,"name":"Temporary change"}),
        )?;
        Ok(TestStep::WaitFrames(1))
    }

    fn after_each(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<(), TestFailure> {
        acacia_test::engine::editor_route(test, api::EDITOR_SESSION_APPLICATION_SAVE_ALL, json!({}))?;
        test.observe("editor_cleanup", true)
    }
}

#[test]
fn real_native_case_keeps_the_authoring_session_through_frames_and_teardown() {
    use acacia_editor_play::PlayModeBackend;
    let root = project();
    let descriptor = acacia_test::native::discover()
        .unwrap()
        .into_iter()
        .find(|case| case.name == "AuthoringCase")
        .unwrap();
    let mut backend = crate::RuntimePlayBackend::new(&[]);
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: root.path().to_owned(),
            id: descriptor.id,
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
    assert!(matches!(response, TestSessionResponse::Progress { .. }), "{response:?}");
    backend.test_session(TestSessionRequest::Advance).unwrap();
    backend.test_session(TestSessionRequest::Advance).unwrap();
    let TestSessionResponse::Finished { result } = backend
        .test_session(TestSessionRequest::Finish { cancel: false })
        .unwrap()
    else {
        panic!("missing result");
    };
    assert!(result.passed(), "{result:?}");
    assert_eq!(result.frames, 2);
    assert_eq!(result.observations[0].name, "editor_cleanup");
    assert!(!backend.is_active());
    MANAGED_HOST.with(|host| assert!(host.borrow().is_none()));
}

#[acacia_test]
#[derive(Default)]
struct AuthoringGameplayInput;
impl ScriptTest for AuthoringGameplayInput {
    fn resume(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        test.input.press("Space");
        Ok(TestStep::Complete)
    }
}

#[acacia_test]
#[derive(Default)]
struct AuthoringGameplayUI;
impl ScriptTest for AuthoringGameplayUI {
    fn resume(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        test.ui_element("fixture", "submit").click();
        Ok(TestStep::Complete)
    }
}

#[test]
fn generic_gameplay_commands_cannot_succeed_against_the_authoring_scheduler() {
    use acacia_editor_play::PlayModeBackend;
    let root = project();
    for name in ["AuthoringGameplayInput", "AuthoringGameplayUI"] {
        let descriptor = acacia_test::native::discover()
            .unwrap()
            .into_iter()
            .find(|case| case.name == name)
            .unwrap();
        let mut backend = crate::RuntimePlayBackend::new(&[]);
        let response = backend
            .test_session(TestSessionRequest::Start {
                project_root: root.path().into(),
                id: descriptor.id,
                options: Box::new(TestOptions {
                    host: TestHost::Editor,
                    fixture: "fixture".into(),
                    ..Default::default()
                }),
                artifact_root: root.path().join(name),
                user_root: root.path().join("user"),
                update_baselines: false,
                import_worker: None,
            })
            .unwrap();
        assert!(matches!(response, TestSessionResponse::Progress { .. }), "{response:?}");
        backend.test_session(TestSessionRequest::Advance).unwrap();
        let TestSessionResponse::Finished { result } = backend
            .test_session(TestSessionRequest::Finish { cancel: false })
            .unwrap()
        else {
            panic!("missing result")
        };
        assert_eq!(result.status, acacia_test::TestStatus::Failed, "{result:?}");
        assert_eq!(result.failures[0].kind, FailureKind::Capability, "{result:?}");
        assert!(result.failures[0].message.contains("Editor authoring session"));
        assert!(!backend.is_active());
        MANAGED_HOST.with(|host| assert!(host.borrow().is_none()));
    }
}
