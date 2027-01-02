use acacia_editor_play::{PlayModeBackend, PlayViewport};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_script_host::ctx::ScriptCtx;
use acacia_test::{
    ProjectTestWorker, TestFailure, TestOptions, TestPresentation, TestSessionRequest, TestSessionResponse,
    acacia_test,
    native::{self, ScriptTest, TestContext, TestStep},
};

#[acacia_test]
#[derive(Default)]
struct LiveFrames;
impl ScriptTest for LiveFrames {
    fn resume(&mut self, cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        let camera = cx
            .resolve_node(test.fixture.node("Camera")?)
            .ok_or_else(|| TestFailure::assertion("camera not loaded"))?;
        let color = if test.frame() == 1 {
            acacia_core::Color::RED
        } else {
            acacia_core::Color::GREEN
        };
        let camera = cx
            .get_on_mut::<acacia_render3d::Camera3D>(camera)
            .ok_or_else(|| TestFailure::assertion("camera not exposed"))?;
        camera.set_clear_mode(acacia_render::camera::CameraClearMode::SolidColor);
        camera.set_clear_color(color);
        test.capture_frame(format!("frame-{}", test.frame()), None)?;
        Ok(if test.frame() == 1 {
            TestStep::WaitFrames(1)
        } else {
            TestStep::Complete
        })
    }
}

#[test]
fn captures_real_script_camera_changes_from_the_running_world() {
    for _ in 0..2 {
        capture_running_world();
    }
}

fn capture_running_world() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let (adapter, authored_policy) = match acacia_gpu::test_helpers::gpu_test_adapter_policy() {
        acacia_core::SoftwareAdapterPolicy::Forbid => (Some(acacia_test::TestGpuAdapter::Hardware), "require"),
        acacia_core::SoftwareAdapterPolicy::Require => (Some(acacia_test::TestGpuAdapter::Software), "forbid"),
        // No authored allow exists; a test build replaces forbid with the env policy.
        acacia_core::SoftwareAdapterPolicy::Allow => (None, "forbid"),
    };
    std::fs::write(
        project.path().join("test-project.acaprj"),
        format!("[engine.packages]\nenabled = [\"acacia-rendering3d\", \"acacia-script-rs\"]\n[graphics]\nsoftware_adapter = \"{authored_policy}\"\n"),
    )
    .unwrap();
    acacia_editor_runtime::test_support::publish_empty_editor_imports(project.path());
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    let camera = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(camera);
    app.world.add_component(camera, acacia_render3d::Camera3D::default());
    let mut fixture = acacia_node::save_world_node(&app.world, uuid::Uuid::new_v4(), "LiveFrames", &[camera]).unwrap();
    fixture.nodes[0].name = "Camera".into();
    std::fs::write(project.path().join("scene.node"), toml::to_string(&fixture).unwrap()).unwrap();
    let descriptor = native::discover()
        .unwrap()
        .into_iter()
        .find(|test| test.name == "LiveFrames")
        .unwrap();
    let mut backend = RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post"]);
    backend
        .set_viewport(PlayViewport {
            width: 64,
            height: 64,
            ..Default::default()
        })
        .unwrap();
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: project.path().into(),
            id: descriptor.id,
            options: Box::new(acacia_test::engine::with_test_gpu_adapter(
                descriptor
                    .options
                    .with_fixture("scene.node")
                    .with_presentation(TestPresentation::Offscreen),
                adapter,
            )),
            artifact_root: project.path().join("results"),
            user_root: project.path().join("user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap();
    assert!(matches!(response, TestSessionResponse::Progress { .. }), "{response:?}");
    let selected = backend
        .play_session()
        .unwrap()
        .world()
        .resource::<acacia_gpu::GpuDevice>()
        .adapter_info()
        .device_class;
    if let Some(adapter) = adapter {
        assert_eq!(
            selected == acacia_rhi::DeviceClass::Software,
            adapter == acacia_test::TestGpuAdapter::Software
        );
    }
    backend.test_session(TestSessionRequest::Advance).unwrap();
    backend.test_session(TestSessionRequest::Advance).unwrap();
    let TestSessionResponse::Finished { result } = backend
        .test_session(TestSessionRequest::Finish { cancel: false })
        .unwrap()
    else {
        panic!("missing result")
    };
    assert!(result.passed(), "{result:?}");
    let first = image::open(project.path().join("results/images/frame-1.actual.png"))
        .unwrap()
        .into_rgba8();
    let second = image::open(project.path().join("results/images/frame-2.actual.png"))
        .unwrap()
        .into_rgba8();
    assert_eq!(first.dimensions(), (64, 64));
    assert!(first.pixels().any(|pixel| pixel[0] > pixel[1]));
    assert!(
        second.pixels().any(|pixel| pixel[1] > pixel[0]),
        "captures must see camera changes made by the live native script"
    );
}
