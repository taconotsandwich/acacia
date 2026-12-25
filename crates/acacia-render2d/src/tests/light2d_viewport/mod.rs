use super::*;
use acacia_ecs::world::World;

fn run_system(world: &mut World) {
    use acacia_ecs::{IntoSystem, System};

    let mut system = prepare_light_2d_viewport_system.into_system();
    system.initialize(world);
    system.run(world);
}

#[test]
fn no_op_without_light2d_active() {
    let mut world = World::new();
    world.insert_resource(LightViewport2D::default());
    // No LightActive2D inserted — system must be a silent no-op.
    run_system(&mut world);
    let vp = world.get_resource::<LightViewport2D>().unwrap();
    assert_eq!(vp.world_rect, [0.0; 4]);
    assert_eq!(vp.cam_uniform, [0.0; 4]);
}

#[test]
fn no_op_without_camera() {
    let mut world = World::new();
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(LightActive2D);
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit(100.0));
    // No Camera2D entity spawned.
    run_system(&mut world);
    let vp = world.get_resource::<LightViewport2D>().unwrap();
    assert_eq!(vp.world_rect, [0.0; 4]);
}

#[test]
fn writes_viewport_for_active_camera() {
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(LightActive2D);
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit(100.0));

    // Camera at (0, 0), zoom=1, ppu=100, 800x600 screen.
    // half_h = 600 / (2*100*1) = 3.0, aspect = 800/600 = 1.333
    // half_w = 3.0 * 1.333.. = 4.0
    // rect = [-4, -3, 4, 3]
    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );

    run_system(&mut world);

    let vp = world
        .get_resource::<LightViewport2D>()
        .expect("LightViewport2D should be updated");

    let [min_x, min_y, max_x, max_y] = vp.world_rect;
    assert!((min_x - -4.0).abs() < 1e-4, "min_x={min_x}");
    assert!((min_y - -3.0).abs() < 1e-4, "min_y={min_y}");
    assert!((max_x - 4.0).abs() < 1e-4, "max_x={max_x}");
    assert!((max_y - 3.0).abs() < 1e-4, "max_y={max_y}");

    let [cx, cy, hw, hh] = vp.cam_uniform;
    assert!((cx - 0.0).abs() < 1e-4, "cam_x={cx}");
    assert!((cy - 0.0).abs() < 1e-4, "cam_y={cy}");
    assert!((hw - 4.0).abs() < 1e-4, "half_w={hw}");
    assert!((hh - 3.0).abs() < 1e-4, "half_h={hh}");
}

#[test]
fn cam_uniform_matches_cam_position() {
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(LightActive2D);
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit(100.0));

    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 20.0), 0.0, Vec2::ONE),
    );

    run_system(&mut world);

    let vp = world.get_resource::<LightViewport2D>().unwrap();
    let [cx, cy, _hw, _hh] = vp.cam_uniform;
    assert!((cx - 10.0).abs() < 1e-4, "cam_x should be 10, got {cx}");
    assert!((cy - 20.0).abs() < 1e-4, "cam_y should be 20, got {cy}");
}

#[test]
fn lighting_reconstructs_world_positions_over_the_target_or_the_cameras_viewport() {
    use glam::Vec2;
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(LightActive2D);
    let screen = ScreenSize::new(800, 640);
    world.insert_resource(screen);
    world.insert_resource(PixelsPerUnit(100.0));
    let camera = Camera2D {
        viewport: [0.125, 0.25, 0.5, 0.5],
        ..Default::default()
    };
    let position = Vec2::new(10.0, 20.0);
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, acacia_ecs::engine::world_transform_2d(position, 0.0, Vec2::ONE));
    run_system(&mut world);
    let vp = world.resource::<LightViewport2D>();
    // A pass lights all of the target, or just the camera's viewport.
    let own = acacia_render::engine::viewport_pixel_rect(vp.viewport, 800, 640);
    for rect in [(0, 0, 800, 640), (own.x, own.y, own.width, own.height)] {
        let [cx, cy, hw, hh] = vp.uniform_over(800, 640, rect);
        let (x, y, width, height) = (rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32);
        for point in [
            Vec2::new(100.0, 160.0),
            Vec2::new(300.0, 320.0),
            Vec2::new(500.0, 480.0),
        ] {
            let uv = Vec2::new((point.x - x) / width, (point.y - y) / height);
            let lighting_world = Vec2::new(cx + (uv.x * 2.0 - 1.0) * hw, cy + (1.0 - uv.y * 2.0) * hh);
            let projected_world = crate::screen_to_world(&camera, position, point, &screen, &PixelsPerUnit(100.0));
            assert!(
                (lighting_world - projected_world).length() < 0.001,
                "{rect:?} at {point}: {lighting_world} rather than {projected_world}"
            );
        }
    }
    assert!((vp.world_rect[2] - vp.world_rect[0] - 4.0).abs() < 0.001);
    assert!((vp.world_rect[3] - vp.world_rect[1] - 3.2).abs() < 0.001);
}

#[test]
fn a_camera_with_a_target_texture_lights_the_targets_extent() {
    use acacia_gpu::{RenderTextureRegistry, TextureFormat};
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(LightActive2D);
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit(100.0));
    let mut targets = RenderTextureRegistry::new();
    let target = targets
        .create(200, 100, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture");
    world.insert_resource(targets);

    // half_h = 100 / (2*100*1) = 0.5, half_w = 0.5 * 200/100 = 1.0
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D {
            target_texture: target.value(),
            ..Camera2D::default()
        },
    );
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );

    run_system(&mut world);

    let vp = world.get_resource::<LightViewport2D>().unwrap();
    let [min_x, min_y, max_x, max_y] = vp.world_rect;
    assert!((min_x - -1.0).abs() < 1e-4, "min_x={min_x}");
    assert!((min_y - -0.5).abs() < 1e-4, "min_y={min_y}");
    assert!((max_x - 1.0).abs() < 1e-4, "max_x={max_x}");
    assert!((max_y - 0.5).abs() < 1e-4, "max_y={max_y}");
    let [_, _, hw, hh] = vp.cam_uniform;
    assert!((hw - 1.0).abs() < 1e-4, "half_w={hw}");
    assert!((hh - 0.5).abs() < 1e-4, "half_h={hh}");
}

#[test]
fn follows_the_exclusive_camera() {
    use crate::camera_selection::ExclusiveCamera2D;
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(LightActive2D);
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit(100.0));
    let mut spawn = |priority, x| {
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera2D {
                priority,
                ..Camera2D::default()
            },
        );
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_2d(Vec2::new(x, 0.0), 0.0, Vec2::ONE),
        );
        entity
    };
    let named = spawn(0, 10.0);
    spawn(1, 0.0);
    world.insert_resource(ExclusiveCamera2D(named));

    run_system(&mut world);

    let vp = world.get_resource::<LightViewport2D>().unwrap();
    let [cx, _cy, _hw, _hh] = vp.cam_uniform;
    assert!((cx - 10.0).abs() < 1e-4, "cam_x should be 10, got {cx}");
}

#[test]
fn output_preparation_uses_the_camera_being_rendered() {
    use glam::Vec2;
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightActive2D);
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(ScreenSize::new(64, 64));
    world.insert_resource(PixelsPerUnit(1.0));
    let mut spawn = |priority, x| {
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera2D {
                priority,
                viewport: [0.0, 0.0, 0.5, 1.0],
                ..Default::default()
            },
        );
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_2d(Vec2::new(x, 0.0), 0.0, Vec2::ONE),
        );
        entity
    };
    let first = spawn(0, -64.0);
    spawn(1, 64.0);
    run_system(&mut world);
    assert_eq!(world.resource::<LightViewport2D>().cam_uniform[0], 64.0);
    world.insert_resource(acacia_render::CurrentRenderCamera {
        entity: Some(first),
        is_main: false,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera2D),
        culling_mask: u32::MAX,
    });
    crate::camera_jobs::prepare_render2d_output(&mut world);
    assert_eq!(
        world.resource::<LightViewport2D>().cam_uniform,
        [-64.0, 0.0, 16.0, 32.0]
    );
    assert_eq!(
        world.resource::<LightViewport2D>().world_rect,
        [-80.0, -32.0, -48.0, 32.0]
    );
}

#[test]
fn letterboxed_camera_passes_exact_pixel_bounds_without_round_trip_drift() {
    use crate::camera2d::{PixelFramingMode, PixelScalingMode};
    use glam::{UVec2, Vec2};

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightActive2D);
    world.insert_resource(LightViewport2D::default());
    // At width 642, a 320x180 letterboxed camera renders into active_pixels = (1, 0, 640, 360);
    // round-tripping normalized floats through floor/ceil would turn that into (0, 0, 641, 360).
    world.insert_resource(ScreenSize::new(642, 360));
    world.insert_resource(PixelsPerUnit(16.0));
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_reference_resolution(UVec2::new(320, 180))
            .with_framing_mode(PixelFramingMode::Letterbox),
    );
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );

    run_system(&mut world);

    let vp = world.resource::<LightViewport2D>();
    assert_eq!(
        vp.viewport_pixels,
        Some(acacia_render::CameraViewportPixels {
            x: 1,
            y: 0,
            width: 640,
            height: 360,
        })
    );
    assert_eq!(vp.uniform_over(642, 360, (1, 0, 640, 360)), vp.cam_uniform);
}

#[test]
fn free_camera_uses_normalized_viewport_on_output_larger_than_screen_size() {
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightActive2D);
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit(100.0));

    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D {
            viewport: [0.25, 0.25, 0.5, 0.5],
            ..Camera2D::default()
        },
    );
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 20.0), 0.0, Vec2::ONE),
    );

    run_system(&mut world);

    let vp = world.resource::<LightViewport2D>();

    // On an output twice ScreenSize (1600x1200), the normalized [0.25, 0.25, 0.5, 0.5]
    // viewport covers (400, 300, 800, 600), matching main's normalized behaviour.
    let expected_on_main = LightViewport2D {
        viewport_pixels: None,
        ..*vp
    };
    assert_eq!(
        vp.uniform_over(1600, 1200, (400, 300, 800, 600)),
        expected_on_main.uniform_over(1600, 1200, (400, 300, 800, 600))
    );
    assert_eq!(
        vp.uniform_over(1600, 1200, (0, 0, 1600, 1200)),
        expected_on_main.uniform_over(1600, 1200, (0, 0, 1600, 1200))
    );
    assert_eq!(vp.viewport_pixels, None);
}
