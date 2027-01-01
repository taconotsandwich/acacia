#[test]
fn canvas_state_layout_root_follows_dom_root() {
    let mut child = crate::DomNode::new("span");
    child.parent = Some(1);
    let mut body = crate::DomNode::new("body");
    body.children.push(0);
    let dom = DomTree::from_nodes(vec![child, body], 1);
    let document = crate::test_support::from_dom(dom, Vec::new());

    let mut world = World::new();
    let canvas = world.spawn();
    let state = build_canvas_state_from_doc(
        &mut world,
        canvas,
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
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
    );

    let root = state
        .layout_tree
        .root()
        .expect("canvas layout tree should have a root");
    let decoded = acacia_ui_core::UINodeDocument::from_node_asset(&document).unwrap();
    assert_eq!(decoded.element(decoded.root).unwrap().tag, "body");
    assert_eq!(state.layout_tree.node_data(root).entity, state.root());
    assert_eq!(UIWorldViews::new(&world).tree(&state).tag(state.root()), "body");
}

#[test]
fn scaled_overlay_pointer_maps_viewport_position_to_canvas_layout() {
    let (world, state) = scaled_overlay_state([1344.0, 768.0]);
    let mut sizes = HashMap::new();
    sizes.insert(PRIMARY_WINDOW_ID, (1024.0, 768.0));

    let mapped = canvas_pointer_position(&world, &state, [512.0, 384.0], &sizes, None, None)
        .expect("pointer should map into screen-space canvas");
    let (layout_width, layout_height) = canvas_layout_size(&state, 1024.0, 768.0);

    assert!((mapped[0] - layout_width * 0.5).abs() < 0.001);
    assert!((mapped[1] - layout_height * 0.5).abs() < 0.001);
    assert!(
        (mapped[0] - 512.0).abs() > 1.0,
        "mismatched aspect ratio must not hit-test in raw viewport coordinates"
    );
}

#[test]
fn overlay_authoring_pointer_maps_preview_rect_to_target_layout() {
    let (world, state) = scaled_overlay_state([960.0, 448.0]);
    let camera = acacia_core::Entity::new(42, 0);
    let mut preview = UIScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    let sizes = HashMap::new();

    let frame_context = UIFrameContext {
        authoring_preview: Some(preview.clone()),
        ..Default::default()
    };
    assert_eq!(canvas_viewport_size(&state, &frame_context), Some((960.0, 448.0)));
    assert_eq!(
        screen_space_rect(&state, 1024.0, 768.0, 2.0, Some([120, 80, 600, 280]), None,),
        Some([120, 80, 600, 280])
    );

    let mapped = canvas_pointer_position(&world, &state, [420.0, 220.0], &sizes, Some(&preview), None)
        .expect("pointer inside authoring rect should map");
    assert!((mapped[0] - 480.0).abs() < 0.001);
    assert!((mapped[1] - 224.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(&world, &state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
        "pointer outside authoring rect should not hit the overlay canvas"
    );
}

#[test]
fn screen_camera_authoring_pointer_maps_preview_rect_to_target_layout() {
    let document = crate::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let camera = acacia_core::Entity::new(42, 0);
    let mut world = World::new();
    let canvas = world.spawn();
    let state = build_canvas_state_from_doc(
        &mut world,
        canvas,
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceCamera,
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
    );
    let mut preview = UIScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    let sizes = HashMap::new();

    let mapped = canvas_pointer_position(&world, &state, [420.0, 220.0], &sizes, Some(&preview), None)
        .expect("pointer inside authoring rect should map");
    assert!((mapped[0] - 480.0).abs() < 0.001);
    assert!((mapped[1] - 224.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(&world, &state, [100.0, 220.0], &sizes, Some(&preview), None).is_none(),
        "pointer outside authoring rect should not hit the canvas"
    );
}

#[test]
fn screen_camera_runtime_pointer_maps_camera_viewport_to_canvas_layout() {
    let document = crate::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let camera = acacia_core::Entity::new(42, 0);
    let mut world = World::new();
    let canvas = world.spawn();
    let state = build_canvas_state_from_doc(
        &mut world,
        canvas,
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceCamera,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: Some(camera),
            world_placement: None,
            reference_resolution: [500.0, 500.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    let mut sizes = HashMap::new();
    sizes.insert(PRIMARY_WINDOW_ID, (1000.0, 500.0));

    let mapped = canvas_pointer_position(
        &world,
        &state,
        [500.0, 250.0],
        &sizes,
        None,
        Some([0.25, 0.0, 0.5, 1.0]),
    )
    .expect("pointer inside runtime camera viewport maps");
    assert!((mapped[0] - 250.0).abs() < 0.001);
    assert!((mapped[1] - 250.0).abs() < 0.001);

    assert!(
        canvas_pointer_position(
            &world,
            &state,
            [100.0, 250.0],
            &sizes,
            None,
            Some([0.25, 0.0, 0.5, 1.0]),
        )
        .is_none(),
        "pointer outside runtime camera viewport should not hit the canvas"
    );
}

#[test]
fn window_position_from_canvas_inverts_scaled_overlay_and_rejects_world_space() {
    let (_world, state) = scaled_overlay_state([1344.0, 768.0]);
    let mut sizes = HashMap::new();
    sizes.insert(PRIMARY_WINDOW_ID, (1024.0, 768.0));
    let (layout_width, layout_height) = canvas_layout_size(&state, 1024.0, 768.0);

    let mapped = crate::systems::hit_test::window_position_from_canvas(
        &state,
        [layout_width * 0.5, layout_height * 0.5],
        &sizes,
        None,
        None,
    )
    .expect("overlay canvas maps to window coordinates");
    assert!((mapped[0] - 512.0).abs() < 0.001);
    assert!((mapped[1] - 384.0).abs() < 0.001);

    let mut world_space = state;
    world_space.render_mode = crate::canvas::RenderMode::WorldSpace;
    assert_eq!(
        crate::systems::hit_test::window_position_from_canvas(&world_space, [10.0, 10.0], &sizes, None, None),
        None
    );
}

#[test]
fn camera_drawing_into_render_texture_reports_sanitized_viewport_and_texture_size() {
    use acacia_core::Entity;
    use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
    use acacia_render::{CameraViewport, CameraViewportProviders};

    struct DrawnInto(HashMap<Entity, u64>);
    impl acacia_ecs::Resource for DrawnInto {}

    fn providers_viewports(_: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
        viewports.insert(Entity::new(1, 1), CameraViewport::FULL);
        viewports.insert(Entity::new(2, 1), CameraViewport::FULL);
        viewports.insert(
            Entity::new(3, 1),
            CameraViewport {
                x: f32::NAN,
                y: 0.0,
                width: 0.5,
                height: 0.5,
            },
        );
    }

    fn providers_targets(world: &World, targets: &mut HashMap<Entity, u64>) {
        targets.extend(world.resource::<DrawnInto>().0.iter());
    }

    let mut world = World::new();
    let mut registry = RuntimeRenderTextureRegistry::new();
    let live = registry
        .create(64, 32, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture with area is created");
    let gone = registry
        .create(8, 8, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture with area is created");
    assert!(registry.destroy(gone));
    world.insert_resource(registry);
    let (window_cam, texture_cam, destroyed_cam) = (Entity::new(1, 1), Entity::new(2, 1), Entity::new(3, 1));
    world.insert_resource(DrawnInto(HashMap::from([
        (texture_cam, live.value()),
        (destroyed_cam, gone.value()),
    ])));
    let mut providers = CameraViewportProviders::new();
    providers.register_viewport_provider(providers_viewports);
    providers.register_target_texture_provider(providers_targets);
    world.insert_resource(providers);

    let mut viewports = HashMap::new();
    let mut target_sizes = HashMap::new();
    screen_camera_viewports_into(&world, &mut viewports, &mut target_sizes);

    assert_eq!(viewports[&destroyed_cam], CameraViewport::FULL);
    assert_eq!(target_sizes.get(&window_cam), None);
    assert_eq!(target_sizes.get(&texture_cam), Some(&[64, 32]));
    assert_eq!(target_sizes.get(&destroyed_cam), Some(&[0, 0]));
}
