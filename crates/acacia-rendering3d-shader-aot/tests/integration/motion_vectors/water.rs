use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{Vector2, Vector3};
use acacia_ecs::{Phase, Transform3D};
use acacia_light3d::DirectionalLight3D;
use acacia_water::{WaterKind, WaterPlugin, WaterSurface};

struct Jitter;

impl AcaciaRenderFeature for Jitter {
    fn id(&self) -> &'static str {
        "test::water_jitter"
    }

    fn name(&self) -> &str {
        "Water jitter"
    }

    fn jitter(&self) -> bool {
        true
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for Jitter {}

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
        assert!(got.distance(want) < 0.012, "water motion {got:?}, expected {want:?}");
    }
}

fn other_motion(app: &App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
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
        UnlitMaterial::default().with_base_color(acacia_core::Color::new(color[0], color[1], color[2], color[3])),
        Vec2::ZERO,
    );
    *app.world.get_component_mut::<WorldTransform3D>(entity).unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position(position.to_script())
        .with_local_scale(size.to_script())
        .to_world();
    entity
}

struct WaveClock(f64);

impl Resource for WaveClock {}

fn set_wave_clock(world: &mut World) {
    let time = world.resource::<WaveClock>().0;
    let mut surfaces = Vec::new();
    world.query_each::<(Entity, &WaterSurface, &WorldTransform3D), acacia_ecs::Active, ()>(
        |(entity, surface, pose)| surfaces.push((entity, surface.clone(), pose.position().to_glam())),
    );
    acacia_water::engine::water_place(
        &mut world.resource_mut::<acacia_water::Water>(),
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
    other_probe: GpuTextureId,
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
                ("acacia-water", acacia_water::shader_registry::variant_sets()),
            ],
            true,
            samples,
        );
        app.add_plugin(WaterPlugin);
        app.add_exclusive_system_to_set(Phase::PreRender, "PropagateTransforms", World::propagate_transforms_3d);
        app.world.register_component::<Transform3D>("Transform3D");
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = scale;
        look_orthographically(&mut app, camera);
        *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 40.0, 0.0))
            .with_local_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2).to_script())
            .to_world();
        let other = app.world.spawn();
        let mut other_camera = app.world.get_component::<Camera3D>(camera).unwrap().clone();
        other_camera.set_priority(other_camera.priority() + 1);
        app.world.add_component(other, other_camera);
        let pose = *app.world.get_component::<WorldTransform3D>(camera).unwrap();
        app.world.add_component(other, pose);
        install_probe(&mut app, gpu);
        app.world.resource_mut::<AcaciaRenderer>().add_feature(Box::new(Jitter));
        let other_probe = acacia_shader_test_support::texture(
            gpu,
            &mut app.world.resource_mut::<TextureStore>(),
            TextureFormat::Rgba8Unorm,
        );
        app.world
            .resource_mut::<MotionProbe>()
            .outputs
            .insert(other, other_probe);
        app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        let sun = app.world.spawn();
        app.world.add_component(sun, DirectionalLight3D::default());
        app.world.add_component(
            sun,
            acacia_ecs::Transform3D::identity()
                .with_local_rotation(Quat::from_rotation_arc(Vec3::Z, Vec3::new(0.0, -0.8, 0.6)).to_script())
                .to_world(),
        );
        let water = app.world.spawn();
        app.world.add_component(
            water,
            WaterSurface::default()
                .with_kind(WaterKind::Lake)
                .with_wind_speed(0.0)
                .unwrap()
                .with_footprint(Vector2::splat(32.0))
                .unwrap(),
        );
        app.world.add_component(water, Transform3D::default());
        app.world.add_component(water, WorldTransform3D::default());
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
            .query_each_mut::<(&Camera3D, &mut WorldTransform3D), acacia_ecs::Active, ()>(|(_, mut pose)| {
                *pose = acacia_ecs::engine::world_transform_3d(
                    pose.position().to_glam(),
                    Quat::from_rotation_y(std::f32::consts::PI) * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    pose.scale().to_glam(),
                );
            });
        let depth_witness = spawn_cube(
            &mut app,
            UnlitMaterial::default()
                .with_base_color(acacia_core::Color::new(0.0, 1.0, 0.0, 1.0))
                .with_alpha_mode(acacia_core::AlphaMode::Blend),
            Vec2::ZERO,
        );
        *app.world.get_component_mut::<WorldTransform3D>(depth_witness).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, -2.0, 0.0))
            .with_local_scale(Vector3::new(8.0, 0.5, 8.0))
            .to_world();
        let centre = ((32 * SIZE + 32) * 4) as usize;
        app.world.set_active(water, false);
        let (uncovered, _) = render_probed(&mut app, &target, &gpu);
        assert!(
            uncovered[centre + 1] > uncovered[centre] && uncovered[centre + 1] > uncovered[centre + 2],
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
        let mut transform = app.world.get_component_mut::<Transform3D>(water).unwrap();
        let position = transform.local_position().to_glam().with_x(4.0);
        transform.set_local_position(position.to_script());
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(hidden).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() - Vec3::X * 2.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(outside).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X * 2.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(other).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X * 4.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let (_, moved) = render_probed(&mut app, &target, &gpu);
        let second = other_motion(&app, &gpu, other_probe);
        motion_at(&moved, scale, Vec2::splat(32.0), Some(Vec2::new(4.0, 0.0)));
        motion_at(&second, scale, Vec2::splat(32.0), Some(Vec2::ZERO));
        motion_at(&moved, scale, Vec2::new(12.0, 32.0), Some(Vec2::new(2.0, 0.0)));
        let (_, stopped) = render_probed(&mut app, &target, &gpu);
        motion_at(&stopped, scale, Vec2::splat(32.0), Some(Vec2::ZERO));

        let mut destination = *app.world.get_component::<Transform3D>(water).unwrap();
        destination.set_local_position((destination.local_position().to_glam() + Vec3::X * 6.0).to_script());
        app.world.teleport_transform_3d(water, destination).unwrap();
        let (_, jumped) = render_probed(&mut app, &target, &gpu);
        motion_at(&jumped, scale, Vec2::splat(32.0), Some(Vec2::ZERO));
        destination.set_local_position((destination.local_position().to_glam() - Vec3::X * 6.0).to_script());
        app.world.teleport_transform_3d(water, destination).unwrap();
        let mut transform = app.world.get_component_mut::<Transform3D>(water).unwrap();
        let position = transform.local_position().to_glam() + Vec3::X;
        transform.set_local_position(position.to_script());
        let (_, after_jump) = render_probed(&mut app, &target, &gpu);
        motion_at(&after_jump, scale, Vec2::splat(32.0), Some(Vec2::new(1.0, 0.0)));

        app.world.set_active(other, false);
        let mut transform = app.world.get_component_mut::<Transform3D>(water).unwrap();
        let position = transform.local_position().to_glam() + Vec3::X;
        transform.set_local_position(position.to_script());
        render_probed(&mut app, &target, &gpu);
        app.world.set_active(other, true);
        let mut transform = app.world.get_component_mut::<Transform3D>(water).unwrap();
        let position = transform.local_position().to_glam() + Vec3::X * 2.0;
        transform.set_local_position(position.to_script());
        let (_, continuous) = render_probed(&mut app, &target, &gpu);
        let returned = other_motion(&app, &gpu, other_probe);
        motion_at(&continuous, scale, Vec2::splat(32.0), Some(Vec2::new(2.0, 0.0)));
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
                first[..2].iter().zip(&second[..2]).all(|(a, b)| a.abs_diff(*b) <= 1),
                "two outputs of the same view must use the same physical previous field"
            );
            let pixels = (Vec2::new(f32::from(first[0]), f32::from(first[1])) / 255.0 - Vec2::splat(0.5)) * 16.0;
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
        *app.world.get_component_mut::<WaterSurface>(water).unwrap() = WaterSurface::default()
            .with_kind(WaterKind::Ocean)
            .with_wind_speed(12.0)
            .unwrap()
            .with_seed(71);
        render_probed(&mut app, &target, &gpu);
        app.world.resource_mut::<WaveClock>().0 = 3.25;
        let (_, moved) = render_probed(&mut app, &target, &gpu);
        let second = other_motion(&app, &gpu, other_probe);
        wave_motion(&moved, &second, scale, true);
        let (_, stopped) = render_probed(&mut app, &target, &gpu);
        wave_motion(&stopped, &other_motion(&app, &gpu, other_probe), scale, false);

        app.world.set_active(other, false);
        app.world.resource_mut::<WaveClock>().0 = 6.5;
        render_probed(&mut app, &target, &gpu);
        app.world.set_active(other, true);
        app.world.resource_mut::<WaveClock>().0 = 9.75;
        let (_, continuous) = render_probed(&mut app, &target, &gpu);
        let returned = other_motion(&app, &gpu, other_probe);
        wave_motion(&continuous, &continuous, scale, true);
        wave_motion(&returned, &returned, scale, false);

        let mut surface = app.world.get_component_mut::<WaterSurface>(water).unwrap();
        let next_seed = surface.seed() + 1;
        surface.set_seed(next_seed);
        let (_, rebuilt) = render_probed(&mut app, &target, &gpu);
        wave_motion(&rebuilt, &other_motion(&app, &gpu, other_probe), scale, false);
    }
}
