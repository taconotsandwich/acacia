use acacia_ui_mount::engine::UICanvasDocumentHandle;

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

#[test]
fn integer_scale_quantizes_layout_hit_testing_and_preview_to_physical_pixels() {
    let document = acacia_ui_mount::test_support::document(concat!(
        "<style>",
        "html, body { margin: 0; padding: 0; width: 100%; height: 100%; }",
        "#corner { position: absolute; left: 325px; top: 180px; width: 14px; height: 10px; ",
        "background-color: #ff0000; }",
        "#host-slot { position: absolute; left: 10px; top: 12px; width: 97px; height: 53px; }",
        "</style><div id=\"corner\"></div><div id=\"host-slot\"></div>",
    ));
    let doc_handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&doc_handle));
    assert!(acacia_loader::engine::handle_set_loaded(&doc_handle, document));

    let mut world = acacia_ecs::World::new();
    world.register_event::<acacia_loader::AssetEvent>();
    acacia_ui_mount::register_canvas_components(&mut world);
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_ui_mount::systems::UIFrameContext::default());
    world.insert_resource(WindowState {
        width: 1366,
        height: 768,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());

    let entity = world.spawn();
    world.add_component(
        entity,
        UICanvas::default()
            .with_document_id_handle(doc_handle.clone())
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_reference_resolution(Vector2::new(320.0, 180.0))
            .with_screen_match_mode(CanvasScreenMatchMode::Expand)
            .with_integer_scale(true),
    );

    ui_canvas_sync_system(&mut world);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    // 1366 x 768 with Expand against 320 x 180 floors to k = 4 -> (341.5, 192.0).
    let corner_id = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).expect("canvas mounted");
        assert_eq!(state.last_layout_size, Some([341.5, 192.0]));
        let handle = state.element_handle(&world, "corner").expect("#corner handle");
        let corner = state.resolve(&world, handle).expect("#corner entity");
        // Logical window point (330 * 4, 185 * 4) = (1320, 740) maps to (330, 185) inside #corner.
        assert_eq!(
            acacia_ui_mount::canvas_position_from_window(&world, state, [1320.0, 740.0]),
            Some([330.0, 185.0])
        );
        assert_eq!(
            acacia_ui_mount::hit_test_canvas_from_window(&world, state, [1320.0, 740.0]),
            Some(corner)
        );
        corner
    };
    assert_ne!(corner_id, entity);
    assert_eq!(
        world.resource::<UIOverlayDrawList>().entries[0].layout_size,
        [341.5, 192.0]
    );

    // Switching integer_scale off at runtime marks layout dirty and restores continuous Expand scaling.
    world
        .get_component_mut::<UICanvas>(entity)
        .unwrap()
        .set_integer_scale(false);
    ui_canvas_sync_system(&mut world);
    ui_layout_system(&mut world);
    {
        let store = world.resource::<UIDocumentStore>();
        let [w, h] = store.get(entity).unwrap().last_layout_size.unwrap();
        assert!((w - 1366.0 / (768.0 / 180.0)).abs() < 0.01);
        assert!((h - 180.0).abs() < 0.01);
    }

    // Re-enabling integer_scale on a 1.5x fractional HiDPI 1920x1080 physical monitor
    // with [384, 216] reference resolves k = 5 physical pixels -> (384, 216) layout.
    {
        let mut canvas = world.get_component_mut::<UICanvas>(entity).unwrap();
        canvas.set_integer_scale(true);
        canvas.set_reference_resolution(Vector2::new(384.0, 216.0));
    }
    {
        let mut window = world.resource_mut::<WindowState>();
        window.width = 1920;
        window.height = 1080;
        window.scale_factor = 1.5;
    }
    ui_canvas_sync_system(&mut world);
    ui_frame_context_system(&mut world);
    ui_layout_system(&mut world);
    assert_eq!(
        world.resource::<UIDocumentStore>().get(entity).unwrap().last_layout_size,
        Some([384.0, 216.0])
    );

    // A mounted child canvas ignores its own integer_scale and fills its host element's content box.
    let host_slot_handle = world
        .resource::<UIDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle(&world, "host-slot")
        .unwrap();
    let host_slot = world
        .resource::<UIDocumentStore>()
        .get(entity)
        .unwrap()
        .resolve(&world, host_slot_handle)
        .unwrap();
    let child = world.spawn();
    world.add_component(
        child,
        UICanvas::default()
            .with_document_id_handle(doc_handle)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_reference_resolution(Vector2::new(32.0, 18.0))
            .with_integer_scale(true),
    );
    acacia_ui_mount::set_canvas_mount(
        &mut world,
        child,
        Some(acacia_ui_mount::UICanvasMount::new(entity, host_slot)),
    )
    .unwrap();
    ui_canvas_sync_system(&mut world);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert_eq!(
        world.resource::<UIDocumentStore>().get(child).unwrap().last_layout_size,
        Some([97.0, 53.0])
    );

    // Editor authoring preview with 1366x768 physical target at 2.0x target scale
    // quantizes against physical target pixels (k = 3 for [384, 216] -> 455.333 x 256).
    let mut preview = UIScreenCameraAuthoringPreview::default();
    preview.set_main_target(entity, [10, 20, 683, 384], [1366, 768], 2.0);
    world.insert_resource(preview);
    ui_frame_context_system(&mut world);
    ui_layout_system(&mut world);
    let [pw, ph] = world
        .resource::<UIDocumentStore>()
        .get(entity)
        .unwrap()
        .last_layout_size
        .unwrap();
    assert!((pw - 1366.0 / 3.0).abs() < 0.001);
    assert_eq!(ph, 256.0);
}

#[test]
fn camera_frame_overlay_covers_layout_relayout_fallbacks_split_screen_and_bar_passthrough() {
    use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
    use acacia_render::{CameraSourceKind, CameraViewport, CameraViewportProviders};
    use acacia_ui_mount::CanvasFrameMode;
    use acacia_ui_mount::systems::window_hit::{UICanvasTarget, hit_test_window};
    use std::collections::HashMap;

    #[derive(Default)]
    struct TestCameras {
        viewports: HashMap<acacia_core::Entity, CameraViewport>,
        target_textures: HashMap<acacia_core::Entity, u64>,
        main_2d: Option<(acacia_core::Entity, i32)>,
        main_3d: Option<(acacia_core::Entity, i32)>,
    }
    impl acacia_ecs::Resource for TestCameras {}

    fn provide_viewports(
        world: &acacia_ecs::World,
        viewports: &mut HashMap<acacia_core::Entity, CameraViewport>,
    ) {
        if let Some(cams) = world.get_resource::<TestCameras>() {
            viewports.extend(cams.viewports.iter().map(|(&k, &v)| (k, v)));
        }
    }

    fn provide_target_textures(world: &acacia_ecs::World, targets: &mut HashMap<acacia_core::Entity, u64>) {
        if let Some(cams) = world.get_resource::<TestCameras>() {
            targets.extend(cams.target_textures.iter().map(|(&k, &v)| (k, v)));
        }
    }

    fn provide_main_2d(world: &acacia_ecs::World) -> Option<(acacia_core::Entity, i32)> {
        world.get_resource::<TestCameras>()?.main_2d
    }

    fn provide_main_3d(world: &acacia_ecs::World) -> Option<(acacia_core::Entity, i32)> {
        world.get_resource::<TestCameras>()?.main_3d
    }

    let make_doc = |markup: &str| {
        let doc = acacia_ui_mount::test_support::document(markup);
        let handle = Handle::<NodeAsset>::new(AssetId::new());
        assert!(acacia_loader::engine::handle_set_loading(&handle));
        assert!(acacia_loader::engine::handle_set_loaded(&handle, doc));
        handle
    };

    let underlay_doc = make_doc(
        "<style>html, body { margin: 0; padding: 0; width: 100%; height: 100%; } \
         #underlay { width: 100%; height: 100%; }</style><div id=\"underlay\"></div>",
    );
    let hud_doc = make_doc(
        "<style>html, body { margin: 0; padding: 0; width: 100%; height: 100%; } \
         #edge-btn { position: absolute; left: 0; top: 0; width: 20px; height: 20px; }</style>\
         <div id=\"edge-btn\"></div>",
    );

    let mut world = acacia_ecs::World::new();
    world.register_event::<acacia_loader::AssetEvent>();
    acacia_ui_mount::register_canvas_components(&mut world);
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_ui_mount::systems::UIFrameContext::default());
    world.insert_resource(WindowState {
        width: 1000,
        height: 500,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());

    let mut rt_registry = RuntimeRenderTextureRegistry::new();
    let rt = rt_registry
        .create(256, 256, TextureFormat::Rgba8UnormSrgb)
        .expect("render texture");
    world.insert_resource(rt_registry);

    let main_cam = world.spawn();
    let left_cam = world.spawn();
    let right_cam = world.spawn();
    let texture_cam = world.spawn();
    let gone_cam = world.spawn();
    world.despawn(gone_cam);

    let mut test_cams = TestCameras::default();
    test_cams.viewports.insert(
        main_cam,
        CameraViewport {
            x: 0.1,
            y: 0.0,
            width: 0.8,
            height: 1.0,
        },
    );
    test_cams.viewports.insert(
        left_cam,
        CameraViewport {
            x: 0.0,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        },
    );
    test_cams.viewports.insert(
        right_cam,
        CameraViewport {
            x: 0.5,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        },
    );
    test_cams.viewports.insert(texture_cam, CameraViewport::FULL);
    test_cams.target_textures.insert(texture_cam, rt.value());
    test_cams.main_2d = Some((main_cam, 1));
    world.insert_resource(test_cams);

    let mut providers = CameraViewportProviders::new();
    providers.register_viewport_provider(provide_viewports);
    providers.register_target_texture_provider(provide_target_textures);
    providers.register_window_main_camera_provider(CameraSourceKind::Camera2D, provide_main_2d);
    providers.register_window_main_camera_provider(CameraSourceKind::Camera3D, provide_main_3d);
    world.insert_resource(providers);

    let underlay = world.spawn();
    world.add_component(
        underlay,
        UICanvas::default()
            .with_document_id_handle(underlay_doc)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_frame_mode(CanvasFrameMode::Window)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0)),
    );

    let hud = world.spawn();
    world.add_component(
        hud,
        UICanvas::default()
            .with_document_id_handle(hud_doc.clone())
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_frame_mode(CanvasFrameMode::CameraFrame)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_reference_resolution(Vector2::new(400.0, 250.0))
            .with_screen_match_mode(CanvasScreenMatchMode::Expand)
            .with_integer_scale(true)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(1)),
    );

    let step = |world: &mut acacia_ecs::World| {
        ui_canvas_sync_system(world);
        ui_frame_context_system(world);
        ui_style_resolution_system(world);
        ui_layout_system(world);
        ui_paint_system(world);
    };
    let screen_rect_of = |world: &acacia_ecs::World, canvas: acacia_core::Entity| {
        world
            .resource::<UIOverlayDrawList>()
            .entries
            .iter()
            .find(|entry| entry.entity == canvas)
            .and_then(|entry| entry.screen_rect)
    };

    step(&mut world);

    // 1. Main camera frames [100..900, 0..500] -> 800x500 @ k=2 -> 400x250 layout.
    let (underlay_div, edge_btn) = {
        let store = world.resource::<UIDocumentStore>();
        let hud_state = store.get(hud).unwrap();
        assert_eq!(hud_state.last_layout_size, Some([400.0, 250.0]));
        assert_eq!(screen_rect_of(&world, hud), Some([100, 0, 800, 500]));
        let edge_btn = hud_state
            .resolve(&world, hud_state.element_handle(&world, "edge-btn").unwrap())
            .unwrap();
        let underlay_state = store.get(underlay).unwrap();
        let underlay_div = underlay_state
            .resolve(&world, underlay_state.element_handle(&world, "underlay").unwrap())
            .unwrap();

        // Click inside framed left edge hits #edge-btn; click on left bar hits #underlay.
        let edge_hit = hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [102.0, 10.0]).unwrap();
        assert_eq!((edge_hit.canvas, edge_hit.target), (hud, UICanvasTarget::Element(edge_btn)));
        let bar_hit = hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [50.0, 10.0]).unwrap();
        assert_eq!(
            (bar_hit.canvas, bar_hit.target),
            (underlay, UICanvasTarget::Element(underlay_div))
        );
        (underlay_div, edge_btn)
    };
    assert_ne!(underlay_div, edge_btn);

    // 2. Unchanged frame costs zero new layout passes.
    let _ = acacia_ui_mount::test_support::take_counters();
    step(&mut world);
    let steady = acacia_ui_mount::test_support::take_counters();
    assert_eq!(
        steady.get("ui.layout").copied().unwrap_or(0),
        0,
        "unchanged camera frame must not re-run layout"
    );

    // 3. Camera viewport/zoom change triggers same-frame relayout.
    world.resource_mut::<TestCameras>().viewports.insert(
        main_cam,
        CameraViewport {
            x: 0.2,
            y: 0.0,
            width: 0.6,
            height: 1.0,
        },
    );
    step(&mut world);
    let zoomed = acacia_ui_mount::test_support::take_counters();
    assert!(zoomed.get("ui.layout").copied().unwrap_or(0) > 0);
    assert_eq!(
        world.resource::<UIDocumentStore>().get(hud).unwrap().last_layout_size,
        Some([600.0, 500.0])
    );
    assert_eq!(screen_rect_of(&world, hud), Some([200, 0, 600, 500]));

    // 4. Window resize triggers same-frame relayout.
    {
        let mut ws = world.resource_mut::<WindowState>();
        ws.width = 1200;
        ws.height = 600;
    }
    step(&mut world);
    assert!(acacia_ui_mount::test_support::take_counters().get("ui.layout").copied().unwrap_or(0) > 0);
    assert_eq!(screen_rect_of(&world, hud), Some([240, 0, 720, 600]));

    // 5. No main camera at all -> full window, no error.
    world.resource_mut::<TestCameras>().main_2d = None;
    step(&mut world);
    assert_eq!(screen_rect_of(&world, hud), None);
    assert_eq!(
        world.resource::<UIDocumentStore>().get(hud).unwrap().last_layout_size,
        Some([600.0, 300.0])
    );

    // Restore main camera so we can prove explicit invalid targets NEVER fall back to it.
    world.resource_mut::<TestCameras>().main_2d = Some((main_cam, 1));
    step(&mut world);
    assert_eq!(screen_rect_of(&world, hud), Some([240, 0, 720, 600]));

    // 6a. Explicit gone target_camera -> full window (no fallback to main_cam).
    world
        .get_component_mut::<UICanvas>(hud)
        .unwrap()
        .set_target_camera(Some(acacia_render::engine::camera_ref_from_entity_unchecked(gone_cam)));
    step(&mut world);
    assert_eq!(screen_rect_of(&world, hud), None);
    assert_eq!(
        world.resource::<UIDocumentStore>().get(hud).unwrap().last_layout_size,
        Some([600.0, 300.0])
    );

    // 6b. Explicit render-texture target_camera -> full window (no fallback to main_cam).
    world
        .get_component_mut::<UICanvas>(hud)
        .unwrap()
        .set_target_camera(Some(acacia_render::engine::camera_ref_from_entity_unchecked(texture_cam)));
    step(&mut world);
    assert_eq!(screen_rect_of(&world, hud), None);

    // 6c. Explicit active camera then switched inactive -> full window (no fallback to main_cam).
    world
        .get_component_mut::<UICanvas>(hud)
        .unwrap()
        .set_target_camera(Some(acacia_render::engine::camera_ref_from_entity_unchecked(left_cam)));
    step(&mut world);
    assert_eq!(screen_rect_of(&world, hud), Some([0, 0, 600, 600]));

    let saved_left = world.resource_mut::<TestCameras>().viewports.remove(&left_cam).unwrap();
    step(&mut world);
    assert_eq!(screen_rect_of(&world, hud), None);
    world.resource_mut::<TestCameras>().viewports.insert(left_cam, saved_left);

    // 7. Split screen with explicit left and right cameras (works identically for 2D and 3D).
    let right_hud = world.spawn();
    world.add_component(
        right_hud,
        UICanvas::default()
            .with_document_id_handle(hud_doc)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_frame_mode(CanvasFrameMode::CameraFrame)
            .with_target_camera(Some(acacia_render::engine::camera_ref_from_entity_unchecked(right_cam)))
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(2)),
    );
    world
        .get_component_mut::<UICanvas>(hud)
        .unwrap()
        .set_scale_mode(CanvasScaleMode::ConstantPixelSize);
    step(&mut world);

    assert_eq!(screen_rect_of(&world, hud), Some([0, 0, 600, 600]));
    assert_eq!(screen_rect_of(&world, right_hud), Some([600, 0, 600, 600]));
    {
        let store = world.resource::<UIDocumentStore>();
        assert_eq!(store.get(hud).unwrap().last_layout_size, Some([600.0, 600.0]));
        assert_eq!(store.get(right_hud).unwrap().last_layout_size, Some([600.0, 600.0]));
        let left_hit = hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [5.0, 5.0]).unwrap();
        assert_eq!(left_hit.canvas, hud);
        let right_hit = hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [605.0, 5.0]).unwrap();
        assert_eq!(right_hit.canvas, right_hud);
    }
}
