use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_node::NodeComponentRegistry;
use acacia_render::RenderPipeline;
use acacia_rendering_editor::viewport_world::app::build_editor_viewport_app;

#[test]
fn editor_viewport_app_registers_ui_preview_path() {
    crate::initialize_editor_registry();
    let app = build_editor_viewport_app();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("UICanvas").is_some(),
        "Viewport must preserve UICanvas instead of dropping it as unknown"
    );
    assert!(
        app.world
            .get_resource::<acacia_ui_mount::UiDocumentAssets>()
            .is_some(),
        "Viewport must provide the UI document cache used by UICanvas"
    );
    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    assert!(
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::ui_overlay"),
        "Viewport must install the UI overlay render feature"
    );
    assert!(
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::ui_world_space"),
        "Viewport must install the world-space UI render feature"
    );
}

#[test]
fn styled_ui_canvas_produces_overlay_draw_entries() {
    crate::initialize_editor_registry();
    let document_id = AssetId::new();
    let mut app = build_editor_viewport_app();

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ui_mount::UICanvas {
            document: Handle::new(document_id),
            mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        },
    );

    let markup = acacia_editor_test_support::ui_documents::compiled_bytes(
        r#"
        <html>
          <head>
            <style>
              #hud-panel {
                width: 96px;
                height: 48px;
                background-color: #ff0000;
              }
            </style>
          </head>
          <body>
            <panel id="hud-panel"></panel>
          </body>
        </html>
    "#,
    );
    let document = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_ui_core::CompiledUiDocument>(document_id, &markup);
    app.world
        .get_component_mut::<acacia_ui_mount::UICanvas>(entity)
        .unwrap()
        .document = document;

    app.update();

    let overlay = app
        .world
        .get_resource::<acacia_ui_paint::UiOverlayDrawList>()
        .unwrap();
    assert_eq!(overlay.entries.len(), 1);
    assert!(
        overlay.entries[0].batch_count > 0,
        "overlay canvas must reference at least one UI batch"
    );

    let draw_list = app
        .world
        .get_resource::<acacia_ui_paint::UiDrawList>()
        .unwrap();
    assert!(
        !draw_list.rect_instances.is_empty(),
        "styled overlay UI must generate visible rect geometry"
    );
}
