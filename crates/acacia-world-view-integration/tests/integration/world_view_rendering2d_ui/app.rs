use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Vector2};
use acacia_loader::Handle;
use acacia_rendering_editor::viewport_world::app::build_editor_viewport_app;
use acacia_ui_mount::engine::UICanvasDocumentHandle;

#[test]
fn styled_screen_camera_ui_canvas_produces_camera_draw_entries() {
    crate::initialize_editor_registry();
    let document_id = AssetId::new();
    let mut app = build_editor_viewport_app();

    let camera = app.world.spawn();
    app.world.add_component(camera, acacia_render2d::Camera2D::default());
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ui_mount::UICanvas::default()
            .with_document_id_handle(Handle::new(document_id))
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceCamera)
            .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize)
            .with_target_window(acacia_window::PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_target_camera(Some(acacia_render::engine::camera_ref_from_entity_unchecked(camera)))
            .with_reference_resolution(Vector2::new(960.0, 540.0))
            .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );

    let markup = acacia_editor_test_support::ui_documents::compiled_bytes(
        r#"
        <html>
          <head>
            <style>
              #camera-panel {
                width: 96px;
                height: 48px;
                background-color: #00ff00;
              }
            </style>
          </head>
          <body>
            <div id="camera-panel"></div>
          </body>
        </html>
    "#,
    );
    let document = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_node::NodeAsset>(document_id, &markup);
    app.world
        .get_component_mut::<acacia_ui_mount::UICanvas>(entity)
        .unwrap()
        .set_document_id_handle(document);

    app.update();

    let camera_ui = app
        .world
        .get_resource::<acacia_ui_paint::UIScreenCameraDrawList>()
        .unwrap();
    assert_eq!(camera_ui.entries.len(), 1);
    assert!(
        camera_ui.entries[0].batch_count > 0,
        "screen-camera canvas must reference at least one UI batch"
    );
    assert!(
        !camera_ui.entries[0].depth_test,
        "camera-space UI must preserve DepthTest=false for 2D HUDs"
    );

    let draw_list = app.world.get_resource::<acacia_ui_paint::UIDrawList>().unwrap();
    assert!(
        !draw_list.rect_instances.is_empty(),
        "styled screen-camera UI must generate visible rect geometry"
    );
}
