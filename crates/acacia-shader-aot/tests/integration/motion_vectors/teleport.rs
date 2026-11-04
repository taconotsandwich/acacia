use super::*;
use acacia_ecs::{Children, LocalTransform3D, Parent};

fn local(pose: GlobalTransform3D) -> LocalTransform3D {
    LocalTransform3D {
        position: pose.position,
        rotation: pose.rotation,
        scale: pose.scale,
    }
}

fn check_surface(
    app: &App,
    image: &[u8],
    entity: Entity,
    camera: Entity,
    scale: f32,
    expected: Vec2,
    owned: bool,
) {
    let surface = app
        .world
        .get_component::<GlobalTransform3D>(entity)
        .unwrap();
    let camera = app
        .world
        .get_component::<GlobalTransform3D>(camera)
        .unwrap();
    let x = ((surface.position.x - camera.position.x + 32.0) * scale) as u32;
    let y = ((32.0 - surface.position.y) * scale) as u32;
    let offset = ((y * SIZE + x) * 4) as usize;
    let pixel = &image[offset..offset + 4];
    assert_eq!(pixel[3], 255, "the output probe ran");
    assert_eq!(
        pixel[2],
        if owned { 255 } else { 0 },
        "ownership: {pixel:?}"
    );
    let got = Vec2::new(f32::from(pixel[0]), f32::from(pixel[1])) / 255.0;
    let want = Vec2::splat(0.5) + expected * scale / 16.0;
    assert!(
        got.distance(want) < 0.012,
        "scene motion {got:?}, expected {want:?}"
    );
}

fn second_motion(app: &App, gpu: &GpuDevice, output: TextureHandle) -> Vec<u8> {
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

#[test]
fn teleport_suppresses_only_the_jump_for_every_camera() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let required = acacia_gpu::api::GraphicsFeatures::MULTI_DRAW_INDIRECT
        | acacia_gpu::api::GraphicsFeatures::TEXTURE_BINDING_ARRAY
        | acacia_gpu::api::GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
        | acacia_gpu::api::GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
    let expected_live_batch = gpu.features().contains(required);
    for (samples, scale) in [(1, 1.0), (4, 1.0), (1, 0.5), (4, 0.5)] {
        let (mut app, target, camera) = composed_mixed_app(
            &gpu,
            false,
            &[("motion-vectors-test", TEST_SHADERS)],
            true,
            samples,
        );
        look_orthographically(&mut app, camera);
        app.add_exclusive_system_to_set(
            acacia_ecs::Phase::PreRender,
            "PropagateTransforms",
            World::propagate_transforms_3d,
        );
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = scale;
        app.world
            .register_component::<LocalTransform3D>("LocalTransform3D");
        app.world.register_component::<Parent>("Parent");
        app.world.register_component::<Children>("Children");
        let other = app.world.spawn();
        let mut other_camera = app.world.get_component::<Camera3D>(camera).unwrap().clone();
        other_camera.priority += 1;
        let other_pose = *app
            .world
            .get_component::<GlobalTransform3D>(camera)
            .unwrap();
        app.world.add_component(other, other_camera);
        app.world.add_component(other, other_pose);
        install_probe(&mut app, &gpu);
        let other_probe = super::super::render2d_frame::texture(
            &gpu,
            app.world.resource_mut::<TextureStore>(),
            TextureFormat::Rgba8Unorm,
        );
        app.world
            .resource_mut::<MotionProbe>()
            .outputs
            .insert(other, other_probe);
        app.world.register_component::<MeshFilter3D>("MeshFilter3D");
        app.world
            .register_component::<MeshRenderer3D>("MeshRenderer3D");
        let parent = app.world.spawn();
        app.world.add_component(parent, LocalTransform3D::default());
        let children = [
            spawn_cube(&mut app, unlit_blue(), Vec2::new(4.0, 8.0)),
            spawn_cube(&mut app, glowing_blue(), Vec2::new(4.0, 40.0)),
        ];
        let controls = [
            spawn_cube(&mut app, unlit_blue(), Vec2::new(48.0, 8.0)),
            spawn_cube(&mut app, glowing_blue(), Vec2::new(48.0, 40.0)),
        ];
        for entity in children.into_iter().chain(controls) {
            let pose = *app
                .world
                .get_component::<GlobalTransform3D>(entity)
                .unwrap();
            app.world.add_component(entity, local(pose));
        }
        for child in children {
            app.world.set_parent(child, parent);
        }
        render_probed(&mut app, &target, &gpu);
        assert_eq!(
            app.world
                .get_resource::<acacia_material::gpu_driven_unlit::UnlitGpuDrivenState>()
                .is_some(),
            expected_live_batch,
            "live batching must match the device's required features"
        );

        app.world
            .get_component_mut::<LocalTransform3D>(parent)
            .unwrap()
            .position
            .x += 2.0;
        let (_, moved) = render_probed(&mut app, &target, &gpu);
        for child in children {
            check_surface(
                &app,
                &moved,
                child,
                camera,
                scale,
                Vec2::new(2.0, 0.0),
                true,
            );
        }

        let mut destination = *app.world.get_component::<LocalTransform3D>(parent).unwrap();
        destination.position.x += 12.0;
        app.world
            .teleport_transform_3d(parent, destination)
            .unwrap();
        app.world
            .get_component_mut::<GlobalTransform3D>(other)
            .unwrap()
            .position
            .x += 4.0;
        for entity in controls {
            app.world
                .get_component_mut::<LocalTransform3D>(entity)
                .unwrap()
                .position
                .x -= 1.0;
        }
        let (color, jumped) = render_probed(&mut app, &target, &gpu);
        let second = second_motion(&app, &gpu, other_probe);
        for child in children {
            check_surface(&app, &jumped, child, camera, scale, Vec2::ZERO, false);
            check_surface(
                &app,
                &second,
                child,
                other,
                scale,
                Vec2::new(-4.0, 0.0),
                false,
            );
            let pose = app.world.get_component::<GlobalTransform3D>(child).unwrap();
            let x = (pose.position.x + 32.0 - 4.0) as u32;
            let y = (32.0 - pose.position.y) as u32;
            let offset = ((y * SIZE + x) * 4) as usize;
            assert!(
                color[offset + 2] > color[offset],
                "teleported surface is visible at its destination"
            );
        }
        for entity in controls {
            check_surface(
                &app,
                &jumped,
                entity,
                camera,
                scale,
                Vec2::new(-1.0, 0.0),
                true,
            );
            check_surface(
                &app,
                &second,
                entity,
                other,
                scale,
                Vec2::new(-5.0, 0.0),
                true,
            );
        }

        destination.position.x += 12.0;
        app.world
            .teleport_transform_3d(parent, destination)
            .unwrap();
        app.world
            .get_component_mut::<LocalTransform3D>(parent)
            .unwrap()
            .position
            .x += 1.0;
        let (_, after_jump) = render_probed(&mut app, &target, &gpu);
        let second = second_motion(&app, &gpu, other_probe);
        for child in children {
            check_surface(
                &app,
                &after_jump,
                child,
                camera,
                scale,
                Vec2::new(1.0, 0.0),
                true,
            );
            check_surface(
                &app,
                &second,
                child,
                other,
                scale,
                Vec2::new(1.0, 0.0),
                true,
            );
        }

        app.world
            .get_component_mut::<LocalTransform3D>(parent)
            .unwrap()
            .position
            .x += 2.0;
        let equal_pose = *app.world.get_component::<LocalTransform3D>(parent).unwrap();
        app.world.teleport_transform_3d(parent, equal_pose).unwrap();
        let (_, equal) = render_probed(&mut app, &target, &gpu);
        for child in children {
            check_surface(&app, &equal, child, camera, scale, Vec2::ZERO, false);
            app.world.set_active(child, false);
        }
        render_probed(&mut app, &target, &gpu);
        app.world
            .teleport_transform_3d(parent, LocalTransform3D::default())
            .unwrap();
        render_probed(&mut app, &target, &gpu);
        for child in children {
            app.world.set_active(child, true);
        }
        let (_, returned) = render_probed(&mut app, &target, &gpu);
        for child in children {
            check_surface(&app, &returned, child, camera, scale, Vec2::ZERO, false);
        }
        app.world
            .get_component_mut::<LocalTransform3D>(parent)
            .unwrap()
            .position
            .x += 2.0;
        let (_, resumed) = render_probed(&mut app, &target, &gpu);
        for child in children {
            check_surface(
                &app,
                &resumed,
                child,
                camera,
                scale,
                Vec2::new(2.0, 0.0),
                true,
            );
        }
    }
}
