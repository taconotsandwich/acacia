#[test]
fn ui_paint_preserves_image_then_child_text_order() {
    let doc = acacia_ui_mount::test_support::document(
        r##"
            <html>
              <head>
                <style>
                  html, body {
                    display: flex;
                    width: 100%;
                    height: 100%;
                    margin: 0;
                    padding: 0;
                  }
                  #panel {
                    display: flex;
                    width: 160px;
                    height: 48px;
                    background-image: url("project://assets/ui/chrome/panel.png");
                    align-items: center;
                    justify-content: center;
                  }
                  #label {
                    display: flex;
                    color: #ffffff;
                    font-size: 16px;
                    line-height: 20px;
                  }
                </style>
              </head>
              <body>
                <div id="panel">
                  <div id="label">Talk</div>
                </div>
              </body>
            </html>
            "##,
    );
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 960,
        height: 540,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let entity = world.spawn();
    let state = build_canvas_state_from_doc(
        &mut world,
        entity,
        &doc,
        None,
        UICanvasBuildConfig {
            mode: acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);

    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);

    let draw_list = world.resource::<UIDrawList>();
    let image_batch = draw_list
        .batches
        .iter()
        .position(|batch| batch.kind == BatchKind::Image)
        .expect("panel background image batch");
    let has_text_after_image = draw_list
        .batches
        .iter()
        .skip(image_batch + 1)
        .any(|batch| batch.kind == BatchKind::Text);
    assert!(
        has_text_after_image,
        "parent background image must paint before child text, batches: {:?}",
        draw_list.batches
    );
}
