use super::*;

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn vec2_approx_eq(a: Vec2, b: Vec2) -> bool {
    approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
}

#[test]
fn default_camera2d_matches_spec() {
    let c = Camera2D::default();
    assert_eq!(c.zoom, 1.0);
    assert_eq!(c.background_color, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(c.priority, 0);
}

#[test]
fn default_constants_match_spec() {
    assert_eq!(DEFAULT_NEAR, -1000.0);
    assert_eq!(DEFAULT_FAR, 1000.0);
    assert_eq!(DEFAULT_ZOOM, 1.0);
    assert_eq!(DEFAULT_PIXELS_PER_UNIT, 100.0);
}

#[test]
fn camera2d_sources_into_collects_enabled_camera_sources() {
    let mut world = acacia_ecs::World::new();
    world.register_enableable_component::<Camera2D>("Camera2D");
    let disabled = world.spawn();
    let enabled = world.spawn();
    world.add_component(
        disabled,
        Camera2D {
            ..Default::default()
        },
    );
    world.add_component(
        enabled,
        Camera2D {
            priority: 12,
            culling_mask: 7,
            target_texture: 99,
            viewport: [0.25, 0.0, 0.5, 1.0],
            clear_mode: CameraClearMode::DepthOnly as u8,
            ..Default::default()
        },
    );

    world.set_component_enabled::<Camera2D>(disabled, false);
    let mut sources = Vec::new();
    camera2d_sources_into(&world, &mut sources);

    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].entity, enabled);
    assert_eq!(sources[0].kind, CameraSourceKind::Camera2D);
    assert_eq!(sources[0].priority, 12);
    assert_eq!(sources[0].clear_mode, CameraClearMode::DepthOnly);
    assert_eq!(sources[0].culling_mask, 7);
    assert_eq!(sources[0].target_texture, Some(99));
}

#[test]
fn collect_camera_sources_uses_registered_camera2d_provider() {
    let mut world = acacia_ecs::World::new();
    world.register_enableable_component::<Camera2D>("Camera2D");
    world.insert_resource(acacia_render::CameraSourceProviders::new());
    world
        .resource_mut::<acacia_render::CameraSourceProviders>()
        .register(camera2d_sources_into);
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D {
            priority: 4,
            ..Default::default()
        },
    );
    let sources = acacia_render::collect_camera_sources(&world);

    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].entity, entity);
    assert_eq!(sources[0].kind, CameraSourceKind::Camera2D);
    assert_eq!(sources[0].priority, 4);
}

#[test]
fn viewport_rect_matches_spec_formula() {
    // zoom=2, ppu=100, screen=(800,600), camera at (10,20).
    // half_w = 800 / (2*100*2) = 2.0
    // half_h = 600 / (2*100*2) = 1.5
    // Wait — formula uses half_h = screen.height / (2*ppu*zoom), then
    // half_w = half_h * aspect.
    // half_h = 600 / (2*100*2) = 1.5
    // aspect = 800 / 600 = 1.333..
    // half_w = 1.5 * 1.333 = 2.0
    // rect: [10-2, 10+2] x [20-1.5, 20+1.5] = [8,12] x [18.5, 21.5]
    let cam = Camera2D {
        zoom: 2.0,
        ..Default::default()
    };
    let r = viewport_rect(
        &cam,
        Vec2::new(10.0, 20.0),
        &ScreenSize {
            width: 800,
            height: 600,
        },
        &PixelsPerUnit(100.0),
    );
    assert!(vec2_approx_eq(r.min, Vec2::new(8.0, 18.5)));
    assert!(vec2_approx_eq(r.max, Vec2::new(12.0, 21.5)));
}

#[test]
fn viewport_rect_zoom_zero_is_finite() {
    // Spec failure mode: zoom = 0 must not panic and must produce a
    // finite rect.
    let cam = Camera2D {
        zoom: 0.0,
        ..Default::default()
    };
    let r = viewport_rect(
        &cam,
        Vec2::ZERO,
        &ScreenSize {
            width: 800,
            height: 600,
        },
        &PixelsPerUnit(100.0),
    );
    assert!(r.min.x.is_finite() && r.min.y.is_finite());
    assert!(r.max.x.is_finite() && r.max.y.is_finite());
}

#[test]
fn viewport_rect_ppu_zero_is_finite() {
    let cam = Camera2D::default();
    let r = viewport_rect(
        &cam,
        Vec2::ZERO,
        &ScreenSize {
            width: 800,
            height: 600,
        },
        &PixelsPerUnit(0.0),
    );
    assert!(r.min.x.is_finite() && r.min.y.is_finite());
    assert!(r.max.x.is_finite() && r.max.y.is_finite());
}

#[test]
fn screen_world_round_trip_center() {
    // The screen center maps to the camera position.
    let cam = Camera2D::default();
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let ppu = PixelsPerUnit(100.0);
    let world = screen_to_world(
        &cam,
        Vec2::new(5.0, 7.0),
        Vec2::new(400.0, 300.0),
        &screen,
        &ppu,
    );
    assert!(vec2_approx_eq(world, Vec2::new(5.0, 7.0)));

    let screen_back = world_to_screen(
        &cam,
        Vec2::new(5.0, 7.0),
        Vec2::new(5.0, 7.0),
        &screen,
        &ppu,
    );
    assert!(vec2_approx_eq(screen_back, Vec2::new(400.0, 300.0)));
}

#[test]
fn screen_world_round_trip_offset_point() {
    let cam = Camera2D::default();
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let ppu = PixelsPerUnit(100.0);
    let cam_pos = Vec2::new(5.0, 7.0);
    let world_pt = Vec2::new(6.0, 8.0);
    let screen_pt = world_to_screen(&cam, cam_pos, world_pt, &screen, &ppu);
    let world_back = screen_to_world(&cam, cam_pos, screen_pt, &screen, &ppu);
    assert!(vec2_approx_eq(world_back, world_pt));
}

#[path = "viewport.rs"]
mod viewport;
