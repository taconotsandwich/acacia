// -----------------------------------------------------------------------
// A screen-camera canvas whose camera draws into a render texture is laid
// out and drawn in that texture's pixels, not its window's.
// -----------------------------------------------------------------------

/// The camera the canvas targets and the render texture it draws into, for
/// the providers below.
struct TextureCamera {
    camera: acacia_core::Entity,
    texture: u64,
}

impl acacia_ecs::Resource for TextureCamera {}

/// The camera draws into the right half of its render texture.
fn texture_camera_viewport(
    world: &acacia_ecs::World,
    viewports: &mut std::collections::HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
) {
    let camera = world.resource::<TextureCamera>().camera;
    viewports.insert(
        camera,
        acacia_render::CameraViewport {
            x: 0.5,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        },
    );
}

fn texture_camera_target(
    world: &acacia_ecs::World,
    targets: &mut std::collections::HashMap<acacia_core::Entity, u64>,
) {
    let target = world.resource::<TextureCamera>();
    targets.insert(target.camera, target.texture);
}

#[test]
fn a_canvas_drawn_into_a_render_texture_is_laid_out_in_its_pixels() {
    use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};

    let document = acacia_ui_mount::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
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
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: Some(camera),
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
    // A window at scale 2 the canvas must not be measured against.
    world.insert_resource(WindowState {
        width: 1280,
        height: 720,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    let mut registry = RuntimeRenderTextureRegistry::new();
    let texture = registry
        .create(256, 128, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture with area is created");
    world.insert_resource(registry);
    world.insert_resource(TextureCamera {
        camera,
        texture: texture.value(),
    });
    let mut providers = acacia_render::CameraViewportProviders::new();
    providers.register_viewport_provider(texture_camera_viewport);
    providers.register_target_texture_provider(texture_camera_target);
    world.insert_resource(providers);
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).expect("canvas should be mounted");
        assert_eq!(state.last_layout_size, Some([128.0, 128.0]));
        assert_eq!(
            acacia_ui_mount::canvas_position_from_window(&world, state, [480.0, 100.0]),
            None,
            "a canvas drawn into a render texture is on no window"
        );
    }
    let drawn = |world: &acacia_ecs::World| {
        world
            .resource::<UIScreenCameraDrawList>()
            .entries
            .iter()
            .map(|entry| (entry.layout_size, entry.screen_rect))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        drawn(&world),
        vec![([128.0, 128.0], Some([128, 0, 128, 128]))]
    );

    // With the texture gone the canvas is drawn nowhere.
    assert!(world.resource_mut::<RuntimeRenderTextureRegistry>().destroy(texture));
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);
    assert_eq!(drawn(&world), vec![([128.0, 128.0], None)]);
}
