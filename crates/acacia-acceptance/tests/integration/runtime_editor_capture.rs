use acacia_editor::session::EditorSession;
use acacia_editor_play::{PlayModeBackend, PlayViewport};
use acacia_editor_protocol::routes::api;
use acacia_script_rs::ScriptCtx;
use acacia_test::{
    ProjectTestWorker, TestFailure, TestHost, TestOptions, TestPresentation, TestSessionRequest,
    TestSessionResponse, acacia_test,
    native::{ScriptTest, TestContext, TestStep},
};
use serde_json::json;

use acacia_editor_runtime::RuntimePlayBackend;

#[acacia_test]
#[derive(Default)]
struct AuthoringFrames {
    node: String,
}

impl ScriptTest for AuthoringFrames {
    fn resume(
        &mut self,
        _: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        match test.frame() {
            1 => {
                test.editor_route(
                    api::WORLD_WORLD_NODES_CREATE_NODE,
                    json!({"options":{"name":"CaptureNode","dimension":"3d"}}),
                )?;
                let nodes = test.editor_route(api::WORLD_WORLD_NODES_GET_ROOT_NODES, json!({}))?;
                self.node = nodes
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|node| node["name"] == "CaptureNode")
                    .unwrap()["node"]
                    .as_str()
                    .unwrap()
                    .into();
                test.editor_route(api::WORLD_SELECTION_SET, json!({"node":self.node}))?;
            }
            2 => {
                test.editor_route(
                    api::WORLD_WORLD_NODES_SET_TRANSFORM3_D,
                    json!({"node":self.node,"transform":{
                        "position":[3.0,0.0,0.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0]
                    }}),
                )?;
            }
            _ => {
                test.editor_route(api::UNDO_EDITOR_UNDO_UNDO, json!({}))?;
            }
        }
        let transform = test.editor_route(
            api::WORLD_WORLD_NODES_GET_TRANSFORM3_D,
            json!({"node":self.node}),
        )?;
        let x = if test.frame() == 2 { 3.0 } else { 0.0 };
        assert_eq!(
            transform,
            json!({
                "position":[x,0.0,0.0],
                "rotation":[0.0,0.0,0.0,1.0],
                "scale":[1.0,1.0,1.0]
            }),
            "authoring transform at frame {}",
            test.frame()
        );
        test.capture_frame(format!("authoring-{}", test.frame()), None)?;
        Ok(if test.frame() < 3 {
            TestStep::WaitFrames(1)
        } else {
            TestStep::Complete
        })
    }

    fn after_each(
        &mut self,
        _: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        test.capture_frame("authoring-cleanup", None)
    }
}

#[test]
fn captures_authoring_mutations_and_undo_from_each_scoped_viewport() {
    crate::initialize_editor_registry();
    for _ in 0..2 {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("acacia.toml"),
            "[engine.packages]\nenabled = [\"acacia-rendering3d\", \"acacia-script-rs\"]\n",
        )
        .unwrap();
        EditorSession::create_project(project.path().join("fixture"), None).unwrap();
        let original = EditorSession::open_project(project.path().join("fixture"))
            .unwrap()
            .0
            .to_node_file()
            .unwrap();
        let descriptor = acacia_test::native::discover()
            .unwrap()
            .into_iter()
            .find(|case| case.name == "AuthoringFrames")
            .unwrap();
        let mut backend = RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post"]);
        backend
            .set_viewport(PlayViewport {
                width: 128,
                height: 128,
                ..Default::default()
            })
            .unwrap();
        let response = backend
            .test_session(TestSessionRequest::Start {
                project_root: project.path().into(),
                id: descriptor.id,
                options: TestOptions {
                    host: TestHost::Editor,
                    fixture: "fixture".into(),
                    presentation: TestPresentation::Offscreen,
                    gpu_adapter: match acacia_gpu::test_helpers::gpu_test_adapter_policy() {
                        acacia_gpu::SoftwareAdapterPolicy::Forbid => {
                            Some(acacia_test::TestGpuAdapter::Hardware)
                        }
                        acacia_gpu::SoftwareAdapterPolicy::Require => {
                            Some(acacia_test::TestGpuAdapter::Software)
                        }
                        acacia_gpu::SoftwareAdapterPolicy::Allow => None,
                    },
                    ..Default::default()
                },
                artifact_root: project.path().join("results"),
                user_root: project.path().join("user"),
                update_baselines: false,
            })
            .unwrap();
        assert!(
            matches!(response, TestSessionResponse::Progress { .. }),
            "{response:?}"
        );
        let viewport = acacia_editor_runtime::test_support::editor_capture(&backend).unwrap();
        for _ in 0..3 {
            backend.test_session(TestSessionRequest::Advance).unwrap();
        }
        let TestSessionResponse::Finished { result } = backend
            .test_session(TestSessionRequest::Finish { cancel: false })
            .unwrap()
        else {
            panic!("missing result")
        };
        assert!(result.passed(), "{result:?}");
        assert_eq!(result.frames, 3);
        assert!(!backend.is_active());
        assert!(
            viewport.upgrade().is_none(),
            "the scoped viewport must be released after cleanup"
        );
        for name in [
            "authoring-1",
            "authoring-2",
            "authoring-3",
            "authoring-cleanup",
        ] {
            let path = project
                .path()
                .join(format!("results/images/{name}.actual.png"));
            assert!(path.is_file(), "missing capture {name}");
            assert_eq!(
                image::image_dimensions(&path).unwrap(),
                (128, 128),
                "capture dimensions for {name}"
            );
        }
        let unchanged = EditorSession::open_project(project.path().join("fixture"))
            .unwrap()
            .0
            .to_node_file()
            .unwrap();
        assert_eq!(
            toml::to_string(&original).unwrap(),
            toml::to_string(&unchanged).unwrap()
        );
    }
}
