use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;

#[test]
fn active_camera_viewport_uses_highest_priority_camera() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let low = world.spawn();
    world.add_component(
        low,
        make_camera()
            .with_priority(1)
            .with_viewport(CameraViewport {
                x: 0.0,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            })
            .expect("valid viewport"),
    );
    world.add_component(low, WorldTransform3D::identity());

    let high = world.spawn();
    world.add_component(
        high,
        make_camera()
            .with_priority(10)
            .with_viewport(CameraViewport {
                x: 0.5,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            })
            .expect("valid viewport"),
    );
    world.add_component(high, WorldTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(
        acacia_render::engine::viewport_pixel_rect(output.viewport, 1920, 1080),
        CameraViewportPixels {
            x: 960,
            y: 0,
            width: 960,
            height: 1080,
        }
    );
}

#[test]
fn active_camera_output_carries_render_texture_handle() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let camera = world.spawn();
    world.add_component(
        camera,
        make_camera()
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(42),
            ))
            .unwrap(),
    );
    world.add_component(camera, WorldTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(output.target_texture, Some(42));
}

#[test]
fn camera_render_jobs_are_sorted_by_priority() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    for priority in [5, -1, 10] {
        let entity = world.spawn();
        world.add_component(entity, make_camera().with_priority(priority));
        world.add_component(entity, WorldTransform3D::identity());
    }

    let priorities = camera_render_jobs(&world)
        .into_iter()
        .map(|job| job.camera.priority())
        .collect::<Vec<_>>();
    assert_eq!(priorities, vec![-1, 5, 10]);
}

#[test]
fn camera_render_jobs_render_overlay_stack_after_base() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let base = world.spawn();
    world.add_component(base, make_camera().with_priority(5));
    world.add_component(base, WorldTransform3D::identity());

    let overlay = world.spawn();
    world.add_component(
        overlay,
        make_camera()
            .with_priority(100)
            .with_render_type(CameraRenderType::Overlay)
            .with_clear_mode(CameraClearMode::SolidColor),
    );
    world.add_component(overlay, WorldTransform3D::identity());

    let mut stack = CameraOverlayStack::default();
    stack.add_overlay(base, overlay);
    world.insert_resource(stack);

    let jobs = camera_render_jobs(&world);

    assert_eq!(
        jobs.iter().map(|job| job.entity).collect::<Vec<_>>(),
        vec![base, overlay]
    );
    assert!(jobs[0].is_main);
    assert!(!jobs[1].is_main);
    assert_eq!(jobs[1].settings.color_clear, None);
    assert!(jobs[1].settings.clear_depth);
    assert!(!jobs[1].settings.draws_sky);
}

#[test]
fn camera_render_jobs_skip_unstacked_overlay_camera() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let overlay = world.spawn();
    world.add_component(
        overlay,
        make_camera()
            .with_priority(100)
            .with_render_type(CameraRenderType::Overlay),
    );
    world.add_component(overlay, WorldTransform3D::identity());
    world.insert_resource(CameraOverlayStack::default());

    assert!(camera_render_jobs(&world).is_empty());
}

#[test]
fn active_camera_output_uses_solid_clear_color() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let camera = world.spawn();
    world.add_component(
        camera,
        make_camera()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(1.0, 0.5, 0.25, 0.5)),
    );
    world.add_component(camera, WorldTransform3D::identity());

    let output = active_camera_settings(&world);
    // The linear light of sRGB 1, 0.5 and 0.25; the alpha as it stands.
    let clear = output.color_clear.unwrap();
    let clear = glam::DVec4::new(clear.r, clear.g, clear.b, clear.a);
    assert!(
        clear.abs_diff_eq(glam::DVec4::new(1.0, 0.214_041_14, 0.050_876_09, 0.5), 1e-6),
        "{clear}"
    );
    assert!(output.clear_depth);
    assert!(!output.draws_sky);
}

#[test]
fn active_camera_output_draws_sky_only_for_skybox_clear() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, WorldTransform3D::identity());

    let output = active_camera_settings(&world);
    assert!(output.draws_sky);

    world.add_component(camera, make_camera().with_clear_mode(CameraClearMode::SolidColor));

    let output = active_camera_settings(&world);
    assert!(!output.draws_sky);
}

#[test]
fn active_camera_output_honors_depth_only_and_dont_clear() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let depth_only = world.spawn();
    world.add_component(
        depth_only,
        make_camera()
            .with_priority(1)
            .with_clear_mode(CameraClearMode::DepthOnly),
    );
    world.add_component(depth_only, WorldTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(output.color_clear, None);
    assert!(output.clear_depth);

    let dont_clear = world.spawn();
    world.add_component(
        dont_clear,
        make_camera()
            .with_priority(2)
            .with_clear_mode(CameraClearMode::DontClear),
    );
    world.add_component(dont_clear, WorldTransform3D::identity());

    let output = active_camera_settings(&world);
    assert_eq!(output.color_clear, None);
    assert!(!output.clear_depth);
    assert!(!output.draws_sky);
}

#[test]
fn camera_output_viewport_uses_physical_target_size() {
    let settings = ActiveCameraSettings {
        viewport: CameraViewport::FULL,
        clear_mode: CameraClearMode::SolidColor,
        color_clear: Some(acacia_rhi::Color::BLACK),
        clear_depth: true,
        draws_sky: false,
        environment_effects: acacia_render::camera::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        target_texture: None,
        renderer: None,
        culling_mask: RenderLayerMask::ALL,
    };

    let output = settings.render_output(None, true, None);
    assert_eq!(
        acacia_render::engine::viewport_pixel_rect(output.viewport(), 1920, 1080),
        CameraViewportPixels {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }
    );
}

#[test]
fn partial_camera_viewport_does_not_cover_whole_target() {
    let viewport = acacia_render::engine::viewport_pixel_rect(
        CameraViewport {
            x: 0.25,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        },
        1920,
        1080,
    );

    assert!(!acacia_render::driver::viewport_covers_target(viewport, 1920, 1080));
    assert!(acacia_render::driver::viewport_covers_target(
        acacia_render::engine::viewport_pixel_rect(CameraViewport::FULL, 1920, 1080),
        1920,
        1080
    ));
}

#[test]
fn camera_uniforms_computation() {
    let camera = make_camera();
    let transform = acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 5.0, 10.0), Quat::IDENTITY, Vec3::ONE);

    let pre_exposure = camera.exposure().exposure_multiplier_at(camera.exposure().ev100);
    let view = acacia_render3d::current_render_view_from_camera_3d(Entity::new(1, 0), &camera, &transform, None);
    let uniforms = camera_uniforms(&camera, &transform, pre_exposure, &view, 0);

    assert_eq!(uniforms.camera_position, [0.0, 5.0, 10.0]);
    assert_eq!(uniforms.near, 0.1);
    assert_eq!(uniforms.far, 100.0);
    assert_eq!(uniforms.pre_exposure, pre_exposure);

    let roundtrip =
        glam::Mat4::from_cols_array_2d(&uniforms.view_proj) * glam::Mat4::from_cols_array_2d(&uniforms.inv_view_proj);
    for i in 0..4 {
        for j in 0..4 {
            let expected = if i == j { 1.0 } else { 0.0 };
            assert!(
                (roundtrip.col(i)[j] - expected).abs() < 1e-4,
                "view_proj * inv_view_proj should be identity at [{i}][{j}]: got {}",
                roundtrip.col(i)[j]
            );
        }
    }
}

#[test]
fn camera_uniforms_draw_through_the_jittered_view_and_keep_the_previous_frame() {
    let camera = make_camera();
    let transform = acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 5.0, 10.0), Quat::IDENTITY, Vec3::ONE);
    let unjittered = (camera.view_matrix(&transform) * camera.projection_matrix()).to_glam();
    let previous = Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)) * unjittered;
    let jitter = Vec2::new(0.01, -0.02);
    let view = CurrentRenderView {
        view_projection: Mat4::from_translation(jitter.extend(0.0)) * unjittered,
        previous_view_projection: previous,
        jitter,
        previous_jitter: Vec2::new(-0.03, 0.04),
        ..acacia_render3d::current_render_view_from_camera_3d(Entity::new(1, 0), &camera, &transform, None)
    };

    let uniforms = camera_uniforms(&camera, &transform, 1.0, &view, 5);

    let near = |actual: &[[f32; 4]; 4], expected: Mat4| Mat4::from_cols_array_2d(actual).abs_diff_eq(expected, 1e-5);
    assert!(near(&uniforms.view_proj, view.view_projection));
    assert!(near(
        &uniforms.proj,
        Mat4::from_translation(jitter.extend(0.0)) * camera.projection_matrix().to_glam()
    ));
    assert!(near(&uniforms.inv_view_proj, view.view_projection.inverse()));
    assert!(near(&uniforms.unjittered_view_proj, unjittered));
    assert!(near(&uniforms.prev_view_proj, previous));
    assert_eq!(uniforms.jitter, [0.01, -0.02]);
    assert_eq!(uniforms.prev_jitter, [-0.03, 0.04]);
    assert_eq!(uniforms.frame_index, 5);
}
