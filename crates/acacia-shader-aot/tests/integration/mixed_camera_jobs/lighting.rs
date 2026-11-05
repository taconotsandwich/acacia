use super::*;

#[test]
fn a_camera3d_output_does_not_build_the_camera2d_lighting_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for camera2d_first in [false, true] {
        let (mut app, target, camera3d) = bare_mixed_app(&gpu, true);
        look_at_z0_from_z111(&mut app, camera3d);
        spawn_white_sprite(&mut app, &gpu);
        if camera2d_first {
            let camera2d = app.world.spawn();
            app.world.add_component(
                camera2d,
                Camera2D {
                    priority: -1,
                    clear_mode: CameraClearMode::SolidColor as u8,
                    ..Default::default()
                },
            );
            app.world
                .add_component(camera2d, GlobalTransform2D::default());
        }
        let pixels = render(&mut app, &target, &gpu);
        app.world
            .resource::<acacia_render::RenderGraph>()
            .compile()
            .expect("an output without 2D lighting must have no orphaned light resources");
        assert!(
            Pixel::ToneMappedWhite.matches(pixel(&pixels, 32)),
            "the Camera3D still sees its world sprite: {:?}, prior 2D {camera2d_first}",
            pixel(&pixels, 32)
        );
        let graph = app.world.resource::<acacia_render::RenderGraph>();
        assert!(
            !graph.has_resource("sprite_color") && !graph.has_resource("sprite_normal"),
            "unused 2D light attachments remain in a Camera3D output; 2D first: {camera2d_first}"
        );
    }
}

#[test]
fn a_lit_camera2d_overlay_keeps_the_camera3d_image_behind_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let application = || {
        let (mut app, target, camera3d) = composed_mixed_app(&gpu, true, &[], false, 1);
        app.world
            .get_component_mut::<Camera3D>(camera3d)
            .unwrap()
            .clear_color = [0.2, 0.4, 0.6, 1.0];
        (app, target)
    };
    let reference = {
        let (mut app, target) = application();
        pixel(&render(&mut app, &target, &gpu), 48)
    };
    let (mut app, target) = application();
    spawn_white_sprite(&mut app, &gpu);
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D {
            clear_mode: CameraClearMode::DontClear as u8,
            background_color: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        },
    );
    app.world.add_component(
        camera,
        GlobalTransform2D {
            position: Vec2::new(32.0, 0.0),
            ..Default::default()
        },
    );
    let light = app.world.spawn();
    app.world.add_component(
        light,
        acacia_light2d::AmbientLight2D {
            color: Vec3::ONE,
            intensity: 1.0,
        },
    );
    let pixels = render(&mut app, &target, &gpu);
    let got = pixel(&pixels, 48);
    assert!(
        got.iter()
            .zip(reference)
            .all(|(got, want)| got.abs_diff(want) <= 2),
        "got {got:?}, want the camera3d image behind the loading lit overlay {reference:?}"
    );
    assert!(
        WHITE.matches(pixel(&pixels, 16)),
        "want the lit sprite through the overlay camera, got {:?}, prepared {} sprites",
        pixel(&pixels, 16),
        app.world
            .resource::<acacia_render2d::SpritePreparedFrame>()
            .sprites
            .len()
    );
}

#[test]
fn a_camera3d_lights_its_world_sprites_with_the_projects_2d_lights() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for prior_camera2d in [false, true] {
            for point in [false, true] {
                let (mut app, target, camera3d) =
                    composed_mixed_app(&gpu, true, &[], true, samples);
                look_at_z0_from_z111(&mut app, camera3d);
                spawn_white_sprite(&mut app, &gpu);
                if prior_camera2d {
                    let camera2d = app.world.spawn();
                    app.world.add_component(
                        camera2d,
                        Camera2D {
                            priority: -1,
                            clear_mode: CameraClearMode::SolidColor as u8,
                            ..Default::default()
                        },
                    );
                    app.world.add_component(
                        camera2d,
                        GlobalTransform2D {
                            position: Vec2::splat(1000.0),
                            ..Default::default()
                        },
                    );
                }
                let light = app.world.spawn();
                if point {
                    app.world.add_component(
                        light,
                        acacia_light2d::PointLight2D {
                            color: Vec3::Z,
                            radius: 8.0,
                            intensity: 8.0,
                            ..Default::default()
                        },
                    );
                    app.world.add_component(light, GlobalTransform2D::default());
                } else {
                    app.world.add_component(
                        light,
                        acacia_light2d::AmbientLight2D {
                            color: Vec3::X,
                            intensity: 1.0,
                        },
                    );
                }
                let pixels = render(&mut app, &target, &gpu);
                let got = pixel(&pixels, 32);
                let channel = if point { 2 } else { 0 };
                assert!(
                    got[channel] > 150
                        && got[(channel + 1) % 3] <= 2
                        && got[(channel + 2) % 3] <= 2
                        && got[3] == 255,
                    "{samples} samples, prior 2D {prior_camera2d}, point {point}: got {got:?}, want the project 2D light on the world sprite"
                );
                if point {
                    let outside = pixel(&pixels, 24);
                    assert!(
                        outside[..3].iter().all(|value| *value <= 2),
                        "got {outside:?}, want the point light to stay local on the world sprite"
                    );
                }
            }
        }
    }
}
