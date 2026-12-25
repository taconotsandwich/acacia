// The surface a canvas is measured against, and the display it is rasterized
// for, are both facts of the window it is drawn on. Two windows can differ in
// either: a second window of another size projects its canvases through its
// own size, and a second window on another display rasterizes its glyphs at
// its own scale. Nothing here may read the primary window on another window's
// behalf.

/// A world with two windows that agree on nothing: 800x600 on a 1x display,
/// and 1280x720 on a 2x display.
pub fn two_display_world() -> World {
    let mut world = World::new();
    let mut windows = acacia_window::Windows::from_primary(WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    windows.insert(WindowState {
        id: SECOND_WINDOW,
        width: 2560,
        height: 1440,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    world.insert_resource(windows);
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    world
}

/// Mount a canvas carrying text on `window`.
pub fn mount_text_canvas(world: &mut World, window: acacia_window::WindowId) -> acacia_core::Entity {
    let document = crate::test_support::document(SCALED_TEXT_DOC);
    let entity = world.spawn();
    let state = build_canvas_state_from_doc(
        world,
        entity,
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: window,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [800.0, 600.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);
    entity
}
