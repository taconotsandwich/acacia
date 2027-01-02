use super::*;
use crate::PixelsPerUnit;
use acacia_core::Vector2;
use acacia_ecs::world::World;

fn run_output_prep(world: &mut World) {
    crate::camera_jobs::prepare_render2d_output(world);
}

#[test]
fn no_op_without_light2d_active() {
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit::new(100.0));
    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(5.0, 5.0), 0.0, Vec2::ONE),
    );
    // No LightActive2D inserted — output preparation must leave LightViewport2D untouched.
    run_output_prep(&mut world);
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
    world.insert_resource(PixelsPerUnit::new(100.0));
    // No Camera2D entity spawned.
    run_output_prep(&mut world);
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
    world.insert_resource(PixelsPerUnit::new(100.0));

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

    run_output_prep(&mut world);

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
    world.insert_resource(PixelsPerUnit::new(100.0));

    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 20.0), 0.0, Vec2::ONE),
    );

    run_output_prep(&mut world);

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
    world.insert_resource(PixelsPerUnit::new(100.0));
    let camera = Camera2D {
        viewport: [0.125, 0.25, 0.5, 0.5],
        ..Default::default()
    };
    let position = Vec2::new(10.0, 20.0);
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, acacia_ecs::engine::world_transform_2d(position, 0.0, Vec2::ONE));
    run_output_prep(&mut world);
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
            let projected_world = crate::screen_to_world(
                &camera,
                position,
                point,
                &screen,
                &Render2DSettings::from_ppu(crate::PixelsPerUnit::new(100.0)),
            );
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
    use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightViewport2D::default());
    world.insert_resource(LightActive2D);
    world.insert_resource(ScreenSize::new(800, 600));
    world.insert_resource(PixelsPerUnit::new(100.0));
    let mut targets = RuntimeRenderTextureRegistry::new();
    let target = targets
        .create(200, 100, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture");
    world.insert_resource(targets);

    // half_h = 100 / (2*100*1) = 0.5, half_w = 0.5 * 200/100 = 1.0
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D::default()
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(target.value()),
            ))
            .unwrap(),
    );
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );

    run_output_prep(&mut world);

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
    world.insert_resource(PixelsPerUnit::new(100.0));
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

    run_output_prep(&mut world);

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
    world.insert_resource(PixelsPerUnit::new(1.0));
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
    run_output_prep(&mut world);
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
    use acacia_core::Vector2Int;
    use glam::Vec2;

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(LightActive2D);
    world.insert_resource(LightViewport2D::default());
    // At width 642, a 320x180 letterboxed camera renders into active_pixels = (1, 0, 640, 360);
    // round-tripping normalized floats through floor/ceil would turn that into (0, 0, 641, 360).
    world.insert_resource(ScreenSize::new(642, 360));
    world.insert_resource(PixelsPerUnit::new(16.0));
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_reference_resolution(Vector2Int::new(320, 180))
            .expect("valid reference resolution")
            .with_framing_mode(PixelFramingMode::Letterbox),
    );
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );

    run_output_prep(&mut world);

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
    world.insert_resource(PixelsPerUnit::new(100.0));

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

    run_output_prep(&mut world);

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

#[test]
fn pixel_grid_populates_snap_and_dither_steps_by_camera_mode() {
    use crate::camera2d::{PixelFramingMode, PixelScalingMode, PixelSnapMode};
    use acacia_core::Vector2Int;
    use glam::Vec2;

    let run = |camera: Camera2D, pos: Vec2, screen: ScreenSize, ppu: f32| -> LightViewport2D {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<WorldTransform2D>("WorldTransform2D");
        world.insert_resource(LightActive2D);
        world.insert_resource(LightViewport2D::default());
        world.insert_resource(screen);
        world.insert_resource(PixelsPerUnit::new(ppu));
        let entity = world.spawn();
        world.add_component(entity, camera);
        world.add_component(entity, acacia_ecs::engine::world_transform_2d(pos, 0.0, Vec2::ONE));
        run_output_prep(&mut world);
        *world.resource::<LightViewport2D>()
    };

    // PixelPerfectDirect + PixelSnapMode::Transform at 4x scale (64x32 output for 16x8 ref).
    let direct_transform = run(
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectDirect)
            .with_reference_resolution(Vector2Int::new(16, 8))
            .expect("valid reference resolution")
            .with_framing_mode(PixelFramingMode::Letterbox)
            .with_pixel_snap_mode(Some(PixelSnapMode::Transform))
            .with_zoom(2.0)
            .expect("valid zoom"),
        Vec2::new(1.23, -0.77),
        ScreenSize::new(64, 32),
        16.0,
    );
    let expected_step = 1.0 / (16.0 * 2.0);
    assert!((direct_transform.pixel_grid[0] - direct_transform.world_rect[0]).abs() < 1e-6);
    assert!((direct_transform.pixel_grid[1] - direct_transform.world_rect[1]).abs() < 1e-6);
    assert!((direct_transform.pixel_grid[2] - expected_step).abs() < 1e-6);
    assert!((direct_transform.pixel_grid[3] - expected_step).abs() < 1e-6);

    // PixelPerfectDirect + PixelSnapMode::Vertex activates snap_step.
    let direct_vertex = run(
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectDirect)
            .with_reference_resolution(Vector2Int::new(16, 8))
            .expect("valid reference resolution")
            .with_pixel_snap_mode(Some(PixelSnapMode::Vertex)),
        Vec2::ZERO,
        ScreenSize::new(64, 32),
        1.0,
    );
    assert_eq!(direct_vertex.pixel_grid, [-8.0, -4.0, 1.0, 1.0]);

    // PixelPerfectDirect + PixelSnapMode::None keeps snap_step = 0 while keeping world-locked dither_step.
    let direct_none = run(
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectDirect)
            .with_reference_resolution(Vector2Int::new(16, 8))
            .expect("valid reference resolution")
            .with_pixel_snap_mode(Some(PixelSnapMode::None)),
        Vec2::ZERO,
        ScreenSize::new(64, 32),
        1.0,
    );
    assert_eq!(direct_none.pixel_grid, [0.0, 0.0, 0.0, 1.0]);

    // PixelPerfectViewport with smooth_camera enables snap_step even with PixelSnapMode::None.
    let viewport_smooth = run(
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_reference_resolution(Vector2Int::new(16, 8))
            .expect("valid reference resolution")
            .with_smooth_camera(true)
            .with_pixel_snap_mode(Some(PixelSnapMode::None)),
        Vec2::new(0.25, 0.25),
        ScreenSize::new(64, 32),
        1.0,
    );
    assert!((viewport_smooth.pixel_grid[0] - viewport_smooth.world_rect[0]).abs() < 1e-6);
    assert!((viewport_smooth.pixel_grid[1] - viewport_smooth.world_rect[1]).abs() < 1e-6);
    assert_eq!(viewport_smooth.pixel_grid[2], 1.0);
    assert_eq!(viewport_smooth.pixel_grid[3], 1.0);

    // PixelPerfectViewport without smooth_camera and Free without snap keep snap_step = 0.
    let viewport_plain = run(
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_reference_resolution(Vector2Int::new(16, 8))
            .expect("valid reference resolution"),
        Vec2::ZERO,
        ScreenSize::new(64, 32),
        1.0,
    );
    assert_eq!(viewport_plain.pixel_grid, [0.0, 0.0, 0.0, 1.0]);

    let free_plain = run(Camera2D::default(), Vec2::ZERO, ScreenSize::new(64, 32), 16.0);
    assert_eq!(free_plain.pixel_grid, [0.0, 0.0, 0.0, 1.0 / 16.0]);
}

#[test]
fn pixel_grid_inherits_project_default_snap_mode_and_respects_explicit_none() {
    use crate::camera2d::{PixelPerfectDefaults, PixelScalingMode, PixelSnapMode, PixelUpscaleFilter};
    use acacia_core::Vector2Int;
    use glam::Vec2;

    let run = |camera: Camera2D| -> LightViewport2D {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<WorldTransform2D>("WorldTransform2D");
        world.insert_resource(LightActive2D);
        world.insert_resource(LightViewport2D::default());
        world.insert_resource(ScreenSize::new(64, 32));
        world.insert_resource(crate::PixelsPerUnit::new(1.0));
        world.insert_resource(PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Vertex,
            upscale_filter: PixelUpscaleFilter::Nearest,
        });
        let entity = world.spawn();
        world.add_component(entity, camera);
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
        );
        run_output_prep(&mut world);
        *world.resource::<LightViewport2D>()
    };

    let base = Camera2D::default()
        .with_scaling_mode(PixelScalingMode::PixelPerfectDirect)
        .with_reference_resolution(Vector2Int::new(16, 8))
        .expect("valid reference resolution");
    assert_eq!(run(base).pixel_grid, [-8.0, -4.0, 1.0, 1.0]);
    assert_eq!(
        run(base.with_pixel_snap_mode(Some(PixelSnapMode::None))).pixel_grid,
        [0.0, 0.0, 0.0, 1.0]
    );
}

#[test]
fn prerender_leaves_light_viewport_for_output_preparation() {
    use acacia_app::{App, FrameExecution};
    use acacia_ecs::Transform2D;
    use acacia_node::NodePlugin;

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(crate::SpritePlugin);
    app.add_plugin(acacia_light2d::LightPlugin2D);
    app.world.insert_resource(ScreenSize::new(800, 600));
    app.world.insert_resource(PixelsPerUnit::new(100.0));

    let cam = app.world.spawn();
    app.world.add_component(cam, Camera2D::default());
    app.world.add_component(
        cam,
        Transform2D::identity().with_local_position(Vector2::new(12.0, -4.0)),
    );
    app.world.add_component(cam, WorldTransform2D::default());

    app.run_frame(FrameExecution::UpdateAndRender);
    // Without a render pipeline driving output preparation, PreRender alone
    // must not write LightViewport2D; output preparation writes it from the
    // propagated same-frame WorldTransform2D.
    assert_eq!(app.world.resource::<LightViewport2D>().cam_uniform, [0.0; 4]);

    run_output_prep(&mut app.world);
    let vp = app.world.resource::<LightViewport2D>();
    assert!((vp.cam_uniform[0] - 12.0).abs() < 1e-4, "cam_x={}", vp.cam_uniform[0]);
    assert!((vp.cam_uniform[1] - -4.0).abs() < 1e-4, "cam_y={}", vp.cam_uniform[1]);
}
