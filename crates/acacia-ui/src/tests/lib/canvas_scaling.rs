// -----------------------------------------------------------------------
// What a canvas is scaled and laid out against
// -----------------------------------------------------------------------

#[test]
fn ui_layout_recomputes_when_screen_space_viewport_changes() {
    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &mut world,
            entity,
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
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
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    });

    ui_layout_system(&mut world);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).expect("canvas should exist");
        assert_eq!(state.last_layout_size, Some([800.0, 600.0]));
    }
    {
        let mut ui_document_store = world
            .resource_mut::<UIDocumentStore>();
let state = ui_document_store
            .get_mut(entity)
            .expect("canvas should exist");
        let root = state.root();
        state.geometry_cache.insert(root, NodeGeometry::default());
    }
    {
        let mut window = world.resource_mut::<WindowState>();
        window.width = 1024;
        window.height = 768;
        window.resized = true;
    }

    ui_layout_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    assert_eq!(state.last_layout_size, Some([1024.0, 768.0]));
    assert!(
        state.geometry_cache.get(state.root()).is_none(),
        "viewport resize should clear cached geometry"
    );
}

#[test]
fn scale_with_screen_size_uses_reference_resolution_for_same_aspect_viewport() {
    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &mut world,
            entity,
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 600,
        height: 280,
        scale_factor: 1.0,
        ..WindowState::default()
    });

    ui_layout_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    let [width, height] = state.last_layout_size.expect("layout should run");
    assert!((width - 960.0).abs() < 0.001);
    assert!((height - 448.0).abs() < 0.001);
}

fn layout_size_for_screen_match_mode(
    screen_match_mode: CanvasScreenMatchMode,
    viewport_size: [u32; 2],
) -> [f32; 2] {
    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &mut world,
            entity,
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: viewport_size[0],
        height: viewport_size[1],
        scale_factor: 1.0,
        ..WindowState::default()
    });

    ui_layout_system(&mut world);

    world
        .resource::<UIDocumentStore>()
        .get(entity)
        .expect("canvas should exist")
        .last_layout_size
        .expect("layout should run")
}

#[test]
fn scale_with_screen_size_expand_keeps_layout_area_at_least_reference() {
    let [width, height] =
        layout_size_for_screen_match_mode(CanvasScreenMatchMode::Expand, [1280, 448]);

    assert!((width - 1280.0).abs() < 0.001);
    assert!((height - 448.0).abs() < 0.001);
}

#[test]
fn scale_with_screen_size_shrink_keeps_layout_area_within_reference() {
    let [width, height] =
        layout_size_for_screen_match_mode(CanvasScreenMatchMode::Shrink, [1280, 448]);

    assert!((width - 960.0).abs() < 0.001);
    assert!((height - 336.0).abs() < 0.001);
}

#[test]
fn screen_space_camera_scaled_canvas_uses_full_target_without_authoring_rect() {
    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &mut world,
            entity,
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceCamera,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: Some(camera),
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 1280,
        height: 720,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let camera_entries = &world.resource::<UIScreenCameraDrawList>().entries;
    assert_eq!(camera_entries.len(), 1);
    assert_eq!(camera_entries[0].screen_rect, None);
    assert_eq!(camera_entries[0].target_camera, Some(camera));
}

#[test]
fn screen_space_overlay_scaled_canvas_uses_authoring_preview_rect() {
    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &mut world,
            entity,
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 1280,
        height: 720,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let mut preview = UIScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    world.insert_resource(preview);

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    assert_eq!(state.last_layout_size, Some([960.0, 448.0]));

    let overlay_draw_list = world.resource::<UIOverlayDrawList>();
    let overlay_entries = &overlay_draw_list.entries;
    assert_eq!(overlay_entries.len(), 1);
    assert_eq!(overlay_entries[0].screen_rect, Some([120, 80, 600, 280]));
    assert_eq!(overlay_entries[0].layout_size, [960.0, 448.0]);
    assert_eq!(overlay_entries[0].target_camera, None);
}

#[test]
fn screen_space_camera_scaled_canvas_uses_authoring_preview_rect() {
    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &mut world,
            entity,
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceCamera,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: Some(camera),
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 600,
        height: 280,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let mut preview = UIScreenCameraAuthoringPreview::default();
    preview.set_main_target(entity, [0, 0, 600, 280], [600, 280], 1.0);
    world.insert_resource(preview);

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let camera_entries = &world.resource::<UIScreenCameraDrawList>().entries;
    assert_eq!(camera_entries.len(), 1);
    assert_eq!(camera_entries[0].screen_rect, Some([0, 0, 600, 280]));
    assert_eq!(camera_entries[0].target_camera, Some(camera));
}

#[test]
fn screen_space_camera_authoring_preview_layout_uses_target_size() {
    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UIDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &mut world,
            entity,
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceCamera,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: Some(camera),
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 1280,
        height: 720,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let mut preview = UIScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    world.insert_resource(preview);

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    assert_eq!(state.last_layout_size, Some([960.0, 448.0]));

    let camera_draw_list = world.resource::<UIScreenCameraDrawList>();
    let camera_entries = &camera_draw_list.entries;
    assert_eq!(camera_entries.len(), 1);
    assert_eq!(camera_entries[0].screen_rect, Some([120, 80, 600, 280]));
    assert_eq!(camera_entries[0].layout_size, [960.0, 448.0]);
    assert_eq!(camera_entries[0].target_camera, Some(camera));
}
