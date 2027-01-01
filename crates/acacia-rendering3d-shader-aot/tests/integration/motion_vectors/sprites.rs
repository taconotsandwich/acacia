use super::*;
use crate::scene_fixture::atlas;
use acacia_core::{Rect, Vector2};
use acacia_ecs::WorldTransform2D;
use acacia_render2d::SpriteRenderer;

fn sprite(app: &mut App, gpu: &GpuDevice, minimum: Vec2, alpha: u8) -> Entity {
    let atlas = atlas(app, gpu, [alpha; 4]);
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        Vec2::splat(0.5),
        1.0,
    ));
    let entity = app.world.spawn();
    app.world
        .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(minimum.x + 8.0 - 32.0, 32.0 - minimum.y - 8.0))
            .to_world(),
    );
    entity
}

fn motion_at(image: &[u8], scale: f32, point: Vec2, expected: Option<Vec2>) {
    let point = (point * scale).as_uvec2();
    let index = ((point.y * SIZE + point.x) * 4) as usize;
    let pixel = &image[index..index + 4];
    assert_eq!(pixel[3], 255, "the probe must execute: {pixel:?}");
    assert_eq!(
        pixel[2],
        if expected.is_some() { 255 } else { 0 },
        "sprite motion coverage at {point:?}: {pixel:?}"
    );
    if let Some(expected) = expected {
        let want = Vec2::splat(0.5) + expected * scale / 16.0;
        let got = Vec2::new(f32::from(pixel[0]), f32::from(pixel[1])) / 255.0;
        assert!(
            got.distance(want) < 0.012,
            "sprite motion {got:?}, expected {want:?}, scale={scale}"
        );
    }
}

fn other_image(app: &App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

#[test]
fn world_sprites_write_motion_with_their_coverage_and_view_history() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (lit, samples, scale) in [
        (false, 1, 1.0),
        (false, 4, 1.0),
        (false, 1, 0.5),
        (false, 4, 0.5),
        (true, 1, 1.0),
        (true, 4, 1.0),
        (true, 1, 0.5),
        (true, 4, 0.5),
    ] {
        let (mut app, target, camera) =
            composed_mixed_app(&gpu, lit, &[("motion-vectors-test", TEST_SHADERS)], true, samples);
        look_orthographically(&mut app, camera);
        if lit {
            let light = app.world.spawn();
            app.world.add_component(light, acacia_light2d::AmbientLight::default());
        }
        app.world
            .resource_mut::<AcaciaRenderer>()
            .add_feature(Box::new(acacia_post::AcaciaTemporalAntiAliasingFeature::new()));
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = scale;
        let other = app.world.spawn();
        let mut other_camera = app.world.get_component::<Camera3D>(camera).unwrap().clone();
        other_camera.set_priority(other_camera.priority() + 1);
        let other_transform = *app.world.get_component::<WorldTransform3D>(camera).unwrap();
        app.world.add_component(other, other_camera);
        app.world.add_component(other, other_transform);
        install_probe(&mut app, &gpu);
        let other_probe = acacia_shader_test_support::texture(
            &gpu,
            &mut app.world.resource_mut::<TextureStore>(),
            TextureFormat::Rgba8Unorm,
        );
        app.world
            .resource_mut::<MotionProbe>()
            .outputs
            .insert(other, other_probe);
        let moving = sprite(&mut app, &gpu, Vec2::new(4.0, 8.0), 255);
        let invisible = sprite(&mut app, &gpu, Vec2::new(36.0, 8.0), 0);
        let occluded = sprite(&mut app, &gpu, Vec2::new(4.0, 40.0), 255);
        let partial = sprite(&mut app, &gpu, Vec2::new(36.0, 40.0), 64);
        let mesh = spawn_cube(&mut app, unlit_blue(), Vec2::new(8.0, 40.0));
        let (first_color, first) = render_probed(&mut app, &target, &gpu);
        let offset = ((16 * SIZE + 12) * 4) as usize;
        assert!(
            first_color[offset..offset + 3].iter().all(|value| *value > 128),
            "the opaque sprite must be visible before checking motion"
        );
        motion_at(&first, scale, Vec2::new(12.0, 16.0), Some(Vec2::ZERO));
        motion_at(&first, scale, Vec2::new(44.0, 48.0), Some(Vec2::ZERO));
        motion_at(&first, scale, Vec2::new(44.0, 16.0), None);
        motion_at(&first, scale, Vec2::new(16.0, 48.0), None);

        for entity in [moving, invisible, occluded, partial] {
            let mut wt = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
            *wt = acacia_ecs::engine::world_transform_2d(
                wt.position().to_glam() + Vec2::new(4.0, 2.0),
                wt.rotation(),
                wt.scale().to_glam(),
            );
        }
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(other).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X * 4.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(mesh).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() - Vec3::X * 2.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let (_, moved) = render_probed(&mut app, &target, &gpu);
        for point in [Vec2::new(16.0, 16.0), Vec2::new(48.0, 48.0)] {
            motion_at(&moved, scale, point, Some(Vec2::new(4.0, -2.0)));
        }
        motion_at(&moved, scale, Vec2::new(48.0, 16.0), None);
        motion_at(&moved, scale, Vec2::new(16.0, 48.0), Some(Vec2::new(-2.0, 0.0)));
        let second = other_image(&app, &gpu, other_probe);
        for point in [Vec2::new(12.0, 16.0), Vec2::new(44.0, 48.0)] {
            motion_at(&second, scale, point, Some(Vec2::new(0.0, -2.0)));
        }

        motion_at(&second, scale, Vec2::new(12.0, 48.0), Some(Vec2::new(-6.0, 0.0)));

        let (_, stopped) = render_probed(&mut app, &target, &gpu);
        motion_at(&stopped, scale, Vec2::new(16.0, 16.0), Some(Vec2::ZERO));
        let second = other_image(&app, &gpu, other_probe);
        motion_at(&second, scale, Vec2::new(12.0, 16.0), Some(Vec2::ZERO));
        assert_ne!(
            app.world.resource::<acacia_render::CurrentRenderView>().jitter,
            Vec2::ZERO,
            "the sprite motion must be checked under temporal jitter"
        );
        app.world.set_active(moving, false);
        let (_, hidden) = render_probed(&mut app, &target, &gpu);
        motion_at(&hidden, scale, Vec2::new(16.0, 16.0), None);
        motion_at(&hidden, scale, Vec2::new(48.0, 48.0), Some(Vec2::ZERO));
        let mut wt = app.world.get_component_mut::<WorldTransform2D>(moving).unwrap();
        *wt = acacia_ecs::engine::world_transform_2d(
            wt.position().to_glam() + Vec2::X * 4.0,
            wt.rotation(),
            wt.scale().to_glam(),
        );
        app.world.set_active(moving, true);
        let (_, returned) = render_probed(&mut app, &target, &gpu);
        motion_at(&returned, scale, Vec2::new(20.0, 16.0), Some(Vec2::ZERO));
        let mut wt = app.world.get_component_mut::<WorldTransform2D>(moving).unwrap();
        *wt = acacia_ecs::engine::world_transform_2d(
            wt.position().to_glam() + Vec2::X * 4.0,
            wt.rotation(),
            wt.scale().to_glam(),
        );
        let (_, resumed) = render_probed(&mut app, &target, &gpu);
        motion_at(&resumed, scale, Vec2::new(24.0, 16.0), Some(Vec2::new(4.0, 0.0)));

        let reset_scale = if scale == 1.0 { 0.5 } else { 1.0 };
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = reset_scale;
        let mut wt = app.world.get_component_mut::<WorldTransform2D>(moving).unwrap();
        *wt = acacia_ecs::engine::world_transform_2d(
            wt.position().to_glam() + Vec2::X * 4.0,
            wt.rotation(),
            wt.scale().to_glam(),
        );
        let (_, reset) = render_probed(&mut app, &target, &gpu);
        motion_at(&reset, reset_scale, Vec2::new(28.0, 16.0), Some(Vec2::ZERO));
    }
}
