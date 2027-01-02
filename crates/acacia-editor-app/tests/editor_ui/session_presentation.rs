use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::Vector2;
use acacia_editor_host::presentation::{self, EditorDomForwarder, EditorDomOp};
use acacia_ui_mount::engine::UICanvasDocumentHandle;

#[test]
fn an_ordinary_session_frame_presents_before_the_fixture_lays_out() {
    let (mut app, thread, _) = service_fixture();
    let handle = thread.handle();
    let document = acacia_loader::Handle::new(acacia_core::AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(
        &document,
        load_document("<!DOCTYPE html><html><body><label id=\"note\">authored</label></body></html>")
    ));
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(1))
            .with_reference_resolution(Vector2::new(1280.0, 720.0))
            .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    app.world.resource_mut::<EditorDomForwarder>().present(canvas);
    run_until_idle(&mut app);
    let status = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(&app.world, "note")
        .unwrap();
    handle
        .with_services(move |_| {
            let recorded = presentation::bound().unwrap().record_op(EditorDomOp::SetTextContent {
                canvas: acacia_events::entity_to_u64(canvas),
                element: acacia_events::entity_to_u64(status),
                text: "ordinary session delivery".to_owned(),
            });
            assert_eq!(recorded, Ok(()));
        })
        .unwrap();
    // Run one session tick, then park until the test ends. The barrier runs
    // after that tick, so the ordinary frame is ready before the UI wakes.
    handle.run_frames(std::time::Duration::from_secs(3600), std::task::Waker::noop().clone());
    handle.with_services(|_| ()).unwrap();
    host_frame(&mut app);
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            app.world.resource::<UIDocumentStore>().get(canvas).unwrap(),
            status,
        )
        .as_deref(),
        Ok("ordinary session delivery")
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
