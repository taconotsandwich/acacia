//! A project test's UI step reaches the game through the input it queues.

use acacia_app::{SortLayer, SortOrder};
use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::write_test_manifest;
use acacia_script_host::ctx::ScriptCtx;
use acacia_test::native::{self, ScriptTest, TestContext, TestStep};
use acacia_test::{
    ProjectTestWorker, TestFailure, TestOptions, TestResult, TestSessionRequest, TestSessionResponse, acacia_test,
};
use acacia_ui_mount::{UIDocumentStore, presentation_checked};

#[acacia_test]
#[derive(Default)]
struct WaitingCase;
impl ScriptTest for WaitingCase {
    fn resume(&mut self, _: &mut ScriptCtx<'_>, _: &mut TestContext) -> Result<TestStep, TestFailure> {
        Ok(TestStep::WaitFrames(10))
    }
    fn after_each(&mut self, _: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<(), TestFailure> {
        test.attach_text("cleanup.txt", "canceled");
        Ok(())
    }
}

fn start(name: &str, max_frames: u64, packages: &[&str]) -> (tempfile::TempDir, RuntimePlayBackend) {
    crate::initialize_editor_registry();
    let directory = tempfile::tempdir().unwrap();
    write_test_manifest(directory.path(), packages, "");
    let descriptor = native::discover()
        .unwrap()
        .into_iter()
        .find(|test| test.name == name)
        .unwrap();
    let mut backend = RuntimePlayBackend::new(&[]);
    let response = backend
        .test_session(TestSessionRequest::Start {
            project_root: directory.path().to_owned(),
            id: descriptor.id,
            options: Box::new(TestOptions {
                max_frames,
                ..descriptor.options
            }),
            artifact_root: directory.path().join("results"),
            user_root: directory.path().join("user"),
            update_baselines: false,
            import_worker: None,
        })
        .unwrap();
    assert!(matches!(response, TestSessionResponse::Progress { .. }), "{response:?}");
    (directory, backend)
}

fn finish(backend: &mut RuntimePlayBackend) -> TestResult {
    let TestSessionResponse::Finished { result } = backend
        .test_session(TestSessionRequest::Finish { cancel: false })
        .unwrap()
    else {
        panic!("missing result");
    };
    assert!(!backend.is_active());
    assert!(native::snapshot().is_none());
    *result
}

#[test]
fn semantic_locator_checks_real_state_and_click_uses_production_pointer_routing() {
    let (_project, mut backend) = start("WaitingCase", 10, &["acacia-script-rs"]);
    backend.test_session(TestSessionRequest::Advance).unwrap();
    let aliases = backend.test_fixture_aliases().unwrap().clone();
    let node = aliases["TestRoot"].value();
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let document = acacia_ui_compiler::compile_ui_document(
        "test.html",
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
input { position: absolute; left: 8px; top: 8px; width: 32px; height: 32px; }
</style></head><body><input id="choice" type="checkbox"></body></html>"#,
        &manifest,
    )
    .unwrap();
    {
        let app = backend.play_session_mut().unwrap().app_mut();
        app.add_plugin(acacia_ui::UIPlugin);
        let canvas = app.world.lookup_by_id(node).unwrap();
        let mounted = acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc(
            &mut app.world,
            canvas,
            &document,
            None,
            acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig {
                mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
                scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
                target_window: acacia_window::PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: None,
                world_placement: None,
                reference_resolution: [1280.0, 720.0],
                screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: true,
                face_camera: false,
                clock: acacia_ui_mount::ClockId::REAL,
            },
        );
        app.world.resource_mut::<UIDocumentStore>().insert(canvas, mounted);
        app.world.insert_resource(acacia_window::WindowInputFrames::default());
        acacia_ui_mount::systems::ui_frame_context_system(&mut app.world);
        acacia_ui_mount::systems::style::ui_style_resolution_system(&mut app.world);
        acacia_ui_mount::systems::layout::ui_layout_system(&mut app.world);
    }
    let perform = |backend: &mut RuntimePlayBackend, action| {
        acacia_test_host::Host::execute_ui(
            backend,
            &aliases,
            &acacia_test::UITestTarget::fixture("TestRoot", "choice"),
            action,
        )
    };
    perform(&mut backend, acacia_test::UITestAction::ExpectChecked { value: false }).unwrap();
    let failure = perform(&mut backend, acacia_test::UITestAction::ExpectChecked { value: true }).unwrap_err();
    assert_eq!(
        acacia_test::engine::failure_expected(&failure),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        acacia_test::engine::failure_actual(&failure),
        Some(&serde_json::json!(false))
    );
    perform(&mut backend, acacia_test::UITestAction::Click).unwrap();
    {
        let play = backend.play_session_mut().unwrap();
        crate::play::apply_pending_input(play).unwrap();
        acacia_ui_mount::systems::ui_frame_context_system(play.world_mut());
        acacia_window::sync_window_input_feed(play.world_mut());
        acacia_ui_input::ui_input_system(play.world_mut());
        acacia_window::sync_input_cursor_commands(play.world_mut());
        let canvas = play.world().lookup_by_id(node).unwrap();
        let store = play.world().resource::<UIDocumentStore>();
        let mounted = store.get(canvas).unwrap();
        let element = mounted.element_handle(play.world(), "choice").unwrap();
        assert!(presentation_checked(play.world(), mounted, element).unwrap());
    }
    perform(&mut backend, acacia_test::UITestAction::ExpectChecked { value: true }).unwrap();
    assert!(
        acacia_test_host::Host::execute_ui(
            &mut backend,
            &aliases,
            &acacia_test::UITestTarget::fixture("TestRoot", "missing"),
            acacia_test::UITestAction::Click
        )
        .is_err()
    );
    finish(&mut backend);
}
