use super::*;
use acacia_ecs::{LocalTransform3D, Phase};
use acacia_light3d::DirectionalLight3D;
use acacia_water::{WaterKind, WaterPlugin, WaterSurface};

struct Jitter;

impl RenderFeature for Jitter {
    fn id(&self) -> &'static str {
        "test::water_jitter"
    }

    fn name(&self) -> &str {
        "Water jitter"
    }

    fn jitter(&self) -> bool {
        true
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

fn motion_at(image: &[u8], scale: f32, point: Vec2, expected: Option<Vec2>) {
    let point = (point * scale).as_uvec2();
    let start = ((point.y * SIZE + point.x) * 4) as usize;
    let pixel = &image[start..start + 4];
    assert_eq!(pixel[3], 255, "the motion probe ran: {pixel:?}");
    assert_eq!(
        pixel[2],
        if expected.is_some() { 255 } else { 0 },
        "water coverage at {point:?}: {pixel:?}"
    );
    if let Some(expected) = expected {
        let got = Vec2::new(f32::from(pixel[0]), f32::from(pixel[1])) / 255.0;
        let want = Vec2::splat(0.5) + expected * scale / 16.0;
        assert!(
            got.distance(want) < 0.012,
            "water motion {got:?}, expected {want:?}"
        );
    }
}

fn other_motion(app: &App, gpu: &GpuDevice, output: TextureHandle) -> Vec<u8> {
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn box_at(app: &mut App, position: Vec3, size: Vec3, color: [f32; 4]) -> Entity {
    let entity = spawn_cube(
        app,
        UnlitMaterial {
            base_color: color,
            ..Default::default()
        },
        Vec2::ZERO,
    );
    *app.world
        .get_component_mut::<GlobalTransform3D>(entity)
        .unwrap() = GlobalTransform3D {
        position,
        scale: size,
        ..Default::default()
    };
    entity
}

struct WaveClock(f64);

impl Resource for WaveClock {}

fn set_wave_clock(world: &mut World) {
    let time = world.resource::<WaveClock>().0;
    let mut surfaces = Vec::new();
    world.query_each::<(Entity, &WaterSurface, &GlobalTransform3D), acacia_ecs::Active, ()>(
        |(entity, surface, pose)| surfaces.push((entity, surface.clone(), pose.position)),
    );
    world.resource_mut::<acacia_water::WaterSurfaces>().place(
        surfaces
            .iter()
            .map(|(entity, surface, origin)| (*entity, surface, *origin)),
        time,
    );
}

struct Scene {
    app: App,
    target: FrameTarget,
    other: Entity,
    other_probe: TextureHandle,
    water: Entity,
    hidden: Entity,
    outside: Entity,
}

impl Scene {
    fn new(gpu: &GpuDevice, samples: u32, scale: f32) -> Self {
        let (mut app, target, camera) = composed_mixed_app(
            gpu,
            false,
            &[
                ("motion-vectors-test", TEST_SHADERS),
                ("acacia-water", acacia_water::shader_registry::VARIANT_SETS),
            ],
            true,
            samples,
        );
        app.add_plugin(WaterPlugin);
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            "PropagateTransforms",
            World::propagate_transforms_3d,
        );
        app.world
            .register_component::<LocalTransform3D>("LocalTransform3D");
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = scale;
        look_orthographically(&mut app, camera);
        *app.world
            .get_component_mut::<GlobalTransform3D>(camera)
            .unwrap() = GlobalTransform3D {
            position: Vec3::new(0.0, 40.0, 0.0),
            rotation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ..Default::default()
        };
        let other = app.world.spawn();
        let mut other_camera = app.world.get_component::<Camera3D>(camera).unwrap().clone();
        other_camera.priority += 1;
        app.world.add_component(other, other_camera);
        let pose = *app
            .world
            .get_component::<GlobalTransform3D>(camera)
            .unwrap();
        app.world.add_component(other, pose);
        install_probe(&mut app, gpu);
        app.world
            .resource_mut::<RenderPipeline>()
            .add_feature(Box::new(Jitter));
        let other_probe = super::super::render2d_frame::texture(
            gpu,
            app.world.resource_mut::<TextureStore>(),
            TextureFormat::Rgba8Unorm,
        );
        app.world
            .resource_mut::<MotionProbe>()
            .outputs
            .insert(other, other_probe);
        app.world
            .register_component::<DirectionalLight3D>("DirectionalLight3D");
        let sun = app.world.spawn();
        app.world.add_component(sun, DirectionalLight3D::default());
        app.world.add_component(
            sun,
            GlobalTransform3D {
                rotation: Quat::from_rotation_arc(Vec3::Z, Vec3::new(0.0, -0.8, 0.6)),
                ..Default::default()
            },
        );
        let water = app.world.spawn();
        app.world.add_component(
            water,
            WaterSurface {
                kind: WaterKind::Lake,
                wind_speed: 0.0,
                footprint: Vec2::splat(32.0),
                ..Default::default()
            },
        );
        app.world.add_component(water, LocalTransform3D::default());
        app.world.add_component(water, GlobalTransform3D::default());
        let hidden = box_at(
            &mut app,
            Vec3::new(0.0, -40.0, 0.0),
            Vec3::splat(12.0),
            [1.0, 0.0, 0.0, 1.0],
        );
        let outside = box_at(
            &mut app,
            Vec3::new(-22.0, 2.0, 0.0),
            Vec3::splat(6.0),
            [0.0, 0.0, 1.0, 1.0],
        );
        app.add_resource(WaveClock(0.0));
        app.add_exclusive_system_to_set(Phase::PreRender, "WaterTestClock", set_wave_clock);
        app.schedule
            .configure_set_order(Phase::PreRender, "CollectDrawLists", "WaterTestClock");
        app.schedule
            .configure_set_order(Phase::PreRender, "WaterTestClock", "WaterGpu");
        Self {
            app,
            target,
            other,
            other_probe,
            water,
            hidden,
            outside,
        }
    }
}

#[test]
fn water_writes_motion_for_its_surface_and_each_view_history() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in [(1, 1.0), (4, 1.0), (1, 0.5), (4, 0.5)] {
        let Scene {
            mut app,
            target,
            other,
            other_probe,
            water,
            hidden,
            outside,
        } = Scene::new(&gpu, samples, scale);
        // RH view right = forward cross up: -Y cross -Z = +X.
        // Keep this analytic fixture's world X movement increasing pixel X.
        app.world
            .query_each_mut::<(&Camera3D, &mut GlobalTransform3D), acacia_ecs::Active, ()>(
                |(_, pose)| {
                    pose.rotation = Quat::from_rotation_y(std::f32::consts::PI)
                        * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
                },
            );
        let depth_witness = spawn_cube(
            &mut app,
            UnlitMaterial {
                base_color: [0.0, 1.0, 0.0, 1.0],
                alpha_mode: acacia_material::AlphaMode::Blend,
                ..Default::default()
            },
            Vec2::ZERO,
        );
        *app.world
            .get_component_mut::<GlobalTransform3D>(depth_witness)
            .unwrap() = GlobalTransform3D {
            position: Vec3::new(0.0, -2.0, 0.0),
            scale: Vec3::new(8.0, 0.5, 8.0),
            ..Default::default()
        };
        let centre = ((32 * SIZE + 32) * 4) as usize;
        app.world.set_active(water, false);
        let (uncovered, _) = render_probed(&mut app, &target, &gpu);
        assert!(
            uncovered[centre + 1] > uncovered[centre]
                && uncovered[centre + 1] > uncovered[centre + 2],
            "the transparent post-water depth witness must actually draw"
        );
        app.world.set_active(water, true);
        let (color, first) = render_probed(&mut app, &target, &gpu);
        assert!(
            color[centre + 2] > color[centre],
            "water depth must hide the later green witness and the red opaque mesh: {:?}",
            &color[centre..centre + 4]
        );
        assert!(
            color[centre + 2] > color[centre + 1],
            "the later green draw must fail water depth"
        );
        motion_at(&first, scale, Vec2::splat(32.0), Some(Vec2::ZERO));
        motion_at(&first, scale, Vec2::new(4.0, 4.0), None);

        app.world
            .get_component_mut::<LocalTransform3D>(water)
            .unwrap()
            .position
            .x = 4.0;
        app.world
            .get_component_mut::<GlobalTransform3D>(hidden)
            .unwrap()
            .position
            .x -= 2.0;
        app.world
            .get_component_mut::<GlobalTransform3D>(outside)
            .unwrap()
            .position
            .x += 2.0;
        app.world
            .get_component_mut::<GlobalTransform3D>(other)
            .unwrap()
            .position
            .x += 4.0;
        let (_, moved) = render_probed(&mut app, &target, &gpu);
        let second = other_motion(&app, &gpu, other_probe);
        motion_at(&moved, scale, Vec2::splat(32.0), Some(Vec2::new(4.0, 0.0)));
        motion_at(&second, scale, Vec2::splat(32.0), Some(Vec2::ZERO));
        motion_at(
            &moved,
            scale,
            Vec2::new(12.0, 32.0),
            Some(Vec2::new(2.0, 0.0)),
        );
        let (_, stopped) = render_probed(&mut app, &target, &gpu);
        motion_at(&stopped, scale, Vec2::splat(32.0), Some(Vec2::ZERO));

        let mut destination = *app.world.get_component::<LocalTransform3D>(water).unwrap();
        destination.position.x += 6.0;
        app.world.teleport_transform_3d(water, destination).unwrap();
        let (_, jumped) = render_probed(&mut app, &target, &gpu);
        motion_at(&jumped, scale, Vec2::splat(32.0), Some(Vec2::ZERO));
        destination.position.x -= 6.0;
        app.world.teleport_transform_3d(water, destination).unwrap();
        app.world
            .get_component_mut::<LocalTransform3D>(water)
            .unwrap()
            .position
            .x += 1.0;
        let (_, after_jump) = render_probed(&mut app, &target, &gpu);
        motion_at(
            &after_jump,
            scale,
            Vec2::splat(32.0),
            Some(Vec2::new(1.0, 0.0)),
        );

        app.world.set_active(other, false);
        app.world
            .get_component_mut::<LocalTransform3D>(water)
            .unwrap()
            .position
            .x += 1.0;
        render_probed(&mut app, &target, &gpu);
        app.world.set_active(other, true);
        app.world
            .get_component_mut::<LocalTransform3D>(water)
            .unwrap()
            .position
            .x += 2.0;
        let (_, continuous) = render_probed(&mut app, &target, &gpu);
        let returned = other_motion(&app, &gpu, other_probe);
        motion_at(
            &continuous,
            scale,
            Vec2::splat(32.0),
            Some(Vec2::new(2.0, 0.0)),
        );
        motion_at(&returned, scale, Vec2::splat(32.0), Some(Vec2::ZERO));
    }
}

fn wave_motion(image: &[u8], other: &[u8], scale: f32, moving: bool) {
    let mut covered = 0;
    let mut displaced = 0;
    for y in 20..44 {
        for x in 20..44 {
            let point = (Vec2::new(x as f32, y as f32) * scale).as_uvec2();
            let start = ((point.y * SIZE + point.x) * 4) as usize;
            let first = &image[start..start + 4];
            let second = &other[start..start + 4];
            if first[2] != 255 || second[2] != 255 {
                continue;
            }
            covered += 1;
            assert!(
                first[..2]
                    .iter()
                    .zip(&second[..2])
                    .all(|(a, b)| a.abs_diff(*b) <= 1),
                "two outputs of the same view must use the same physical previous field"
            );
            let pixels = (Vec2::new(f32::from(first[0]), f32::from(first[1])) / 255.0
                - Vec2::splat(0.5))
                * 16.0;
            displaced += usize::from(pixels.length() > 0.15 * scale);
            if !moving {
                assert!(
                    pixels.length() < 0.1,
                    "stopped waves must stop writing deformation: {pixels:?}"
                );
            }
        }
    }
    assert!(covered > 200, "the wave control must actually cover water");
    if moving {
        assert!(
            displaced > 20,
            "time advance must produce resolved wave motion, got {displaced}"
        );
    }
}

#[test]
fn moving_waves_keep_one_previous_field_for_all_outputs() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in [(1, 1.0), (4, 0.5)] {
        let Scene {
            mut app,
            target,
            other,
            other_probe,
            water,
            ..
        } = Scene::new(&gpu, samples, scale);
        *app.world.get_component_mut::<WaterSurface>(water).unwrap() = WaterSurface {
            kind: WaterKind::Ocean,
            wind_speed: 12.0,
            seed: 71,
            ..Default::default()
        };
        render_probed(&mut app, &target, &gpu);
        app.world.resource_mut::<WaveClock>().0 = 3.25;
        let (_, moved) = render_probed(&mut app, &target, &gpu);
        let second = other_motion(&app, &gpu, other_probe);
        wave_motion(&moved, &second, scale, true);
        let (_, stopped) = render_probed(&mut app, &target, &gpu);
        wave_motion(
            &stopped,
            &other_motion(&app, &gpu, other_probe),
            scale,
            false,
        );

        app.world.set_active(other, false);
        app.world.resource_mut::<WaveClock>().0 = 6.5;
        render_probed(&mut app, &target, &gpu);
        app.world.set_active(other, true);
        app.world.resource_mut::<WaveClock>().0 = 9.75;
        let (_, continuous) = render_probed(&mut app, &target, &gpu);
        let returned = other_motion(&app, &gpu, other_probe);
        wave_motion(&continuous, &continuous, scale, true);
        wave_motion(&returned, &returned, scale, false);

        app.world
            .get_component_mut::<WaterSurface>(water)
            .unwrap()
            .seed += 1;
        let (_, rebuilt) = render_probed(&mut app, &target, &gpu);
        wave_motion(
            &rebuilt,
            &other_motion(&app, &gpu, other_probe),
            scale,
            false,
        );
    }
}
