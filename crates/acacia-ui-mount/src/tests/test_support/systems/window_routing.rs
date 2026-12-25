// Which UI a frame of input reaches. Every window is routed on its own facts:
// its own pointers, at its own display scale, through the canvases mounted on
// it. So the reach of a pointer is bounded by the window it arrived on, and
// keys reach only the window the platform says it is typing into -- one window
// can neither hover, type into, nor dismiss another window's UI.

/// A world holding two windows of the same size, one overlay canvas mounted on
/// each, and everything routing reads. Both windows start focused, the way the
/// platform reports a window it has just made.
pub fn two_window_input_world(
    primary: &str,
    second: &str,
) -> (World, acacia_core::Entity, acacia_core::Entity) {
    let window = |id| WindowState {
        id,
        width: 200,
        height: 100,
        scale_factor: 1.0,
        ..WindowState::default()
    };
    let mut world = World::new();
    let mut windows = acacia_window::Windows::from_primary(window(PRIMARY_WINDOW_ID));
    windows.insert(window(SECOND_WINDOW));
    world.insert_resource(windows);
    world.insert_resource(window(PRIMARY_WINDOW_ID));
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let on_primary = mount_routed_canvas(&mut world, primary, PRIMARY_WINDOW_ID, 0);
    let on_second = mount_routed_canvas(&mut world, second, SECOND_WINDOW, 0);
    settle_documents(&mut world);
    (world, on_primary, on_second)
}

/// Mount one overlay canvas of `html` on `window` at `sort_order`.
pub fn mount_routed_canvas(
    world: &mut World,
    html: &str,
    window: acacia_window::WindowId,
    sort_order: i16,
) -> acacia_core::Entity {
    let document = crate::test_support::document(html);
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
            sort_order: SortOrder::new(sort_order),
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 100.0],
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

/// Resolve styles, lay out and shape text for everything mounted, so
/// hit-testing and caret geometry are ready.
pub fn settle_documents(world: &mut World) {
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
}
