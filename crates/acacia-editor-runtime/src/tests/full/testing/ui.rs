use super::*;
use acacia_ui::{UiDocumentStore, presentation_checked};

#[test]
fn semantic_locator_checks_real_state_and_click_uses_production_pointer_routing() {
    let (_project, mut backend) = start("WaitingCase", 10, &["acacia-script-rs", "acacia-ui"]);
    backend.test_session(TestSessionRequest::Advance).unwrap();
    let aliases = backend
        .test_session
        .as_ref()
        .unwrap()
        .case
        .aliases()
        .clone();
    let node = aliases["TestRoot"].uuid();
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let document = acacia_ui_compiler::compile_ui_document(
        "test.html",
        r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
toggle { position: absolute; left: 8px; top: 8px; width: 32px; height: 32px; }
</style></head><body><toggle id="choice"></toggle></body></html>"#,
        &manifest,
    )
    .unwrap();
    {
        let app = &mut backend.session.as_mut().unwrap().app;
        let canvas = app.world.lookup_by_id(node).unwrap();
        let mounted = acacia_ui::systems::build_canvas_state_from_doc(
            &document,
            None,
            acacia_ui::systems::UICanvasBuildConfig {
                mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
                scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
                target_window: acacia_window::PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [1280.0, 720.0],
                screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: true,
                face_camera: false,
            },
        );
        app.world
            .resource_mut::<UiDocumentStore>()
            .insert(canvas, mounted);
        app.world
            .insert_resource(acacia_window::WindowInputFrames::default());
        acacia_ui::systems::ui_frame_context_system(&mut app.world);
        acacia_ui::systems::ui_style_resolution_system(&mut app.world);
        acacia_ui::systems::ui_layout_system(&mut app.world);
    }
    let perform = |backend: &mut RuntimePlayBackend, action| {
        acacia_test_host::Host::execute_ui(
            backend,
            &aliases,
            &acacia_test::UiTestTarget::fixture("TestRoot", "choice"),
            action,
        )
    };
    perform(
        &mut backend,
        acacia_test::UiTestAction::ExpectChecked { value: false },
    )
    .unwrap();
    let failure = perform(
        &mut backend,
        acacia_test::UiTestAction::ExpectChecked { value: true },
    )
    .unwrap_err();
    assert_eq!(failure.expected.as_deref(), Some(&serde_json::json!(true)));
    assert_eq!(failure.actual.as_deref(), Some(&serde_json::json!(false)));
    perform(&mut backend, acacia_test::UiTestAction::Click).unwrap();
    {
        let play = backend.session.as_mut().unwrap();
        crate::full::input::apply_pending_input(play).unwrap();
        acacia_ui::systems::ui_frame_context_system(&mut play.app.world);
        acacia_ui::systems::ui_input_system(&mut play.app.world);
        let canvas = play.app.world.lookup_by_id(node).unwrap();
        let store = play.app.world.resource::<UiDocumentStore>();
        let mounted = store.get(canvas).unwrap();
        assert!(presentation_checked(mounted, mounted.element_handle("choice").unwrap()).unwrap());
    }
    perform(
        &mut backend,
        acacia_test::UiTestAction::ExpectChecked { value: true },
    )
    .unwrap();
    assert!(
        acacia_test_host::Host::execute_ui(
            &mut backend,
            &aliases,
            &acacia_test::UiTestTarget::fixture("TestRoot", "missing"),
            acacia_test::UiTestAction::Click
        )
        .is_err()
    );
    finish(&mut backend);
}
