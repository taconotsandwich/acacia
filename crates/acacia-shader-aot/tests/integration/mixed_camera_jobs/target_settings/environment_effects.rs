use super::*;

use acacia_render::{CameraViewport, EnvironmentEffects};

fn camera_effects_stay_in_their_own_jobs(gpu: &GpuDevice) {
    for disabled in [&[][..], &FORWARD[..]] {
        check_camera_effects(gpu, disabled);
    }
}

fn check_camera_effects(gpu: &GpuDevice, disabled: &[&str]) {
    let (mut app, target, left, _) = world_space_app(gpu, 1, unlit_blue(), RED_SKY);
    for &id in disabled {
        app.world
            .resource_mut::<RenderPipeline>()
            .set_feature_enabled(id, false);
    }
    let mut right_camera = {
        let camera = app.world.get_component_mut::<Camera3D>(left).unwrap();
        camera.priority = 0;
        camera.clear_mode = CameraClearMode::Sky;
        camera.clear_color = [0.0, 0.0, 0.0, 1.0];
        camera.culling_mask = 0;
        camera.viewport = CameraViewport {
            x: 0.0,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        };
        camera.environment_effects = EnvironmentEffects::ALL;
        camera.clone()
    };
    let transform = *app.world.get_component::<GlobalTransform3D>(left).unwrap();
    right_camera.priority = 1;
    right_camera.viewport.x = 0.5;
    right_camera.environment_effects = EnvironmentEffects::NONE;
    let right = app.world.spawn();
    app.world.add_component(right, right_camera);
    app.world.add_component(right, transform);

    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let settings = RenderPipelineSettings {
                render_target: RenderTargetConfig {
                    sample_count: Some(samples),
                    render_scale: Some(scale),
                    ..RenderTargetConfig::default()
                },
                ..RenderPipelineSettings::default()
            };
            let apply = settings.prepare_apply(&app.world).unwrap();
            apply(&mut app.world);

            let all = EnvironmentEffects::ALL;
            let none = EnvironmentEffects::NONE;
            for (frame, masks) in [
                [all, none],
                [none, all],
                [all, all],
                [none, none],
                [all, none],
            ]
            .into_iter()
            .enumerate()
            {
                for (entity, effects) in [left, right].into_iter().zip(masks) {
                    app.world
                        .get_component_mut::<Camera3D>(entity)
                        .unwrap()
                        .environment_effects = effects;
                }
                fill_green(&app, &target, gpu);
                let pixels = render(&mut app, &target, gpu);
                for (viewport, (x, effects)) in [16, 48].into_iter().zip(masks).enumerate() {
                    let got = pixel(&pixels, x);
                    let want = if effects.contains(EnvironmentEffects::SKY) {
                        Pixel::Reddish
                    } else {
                        Pixel::Is([0, 0, 0, 255])
                    };
                    assert!(
                        want.matches(got),
                        "disabled={disabled:?}, samples={samples}, scale={scale}, frame={frame}, viewport={viewport}, \
                         masks={masks:?}: got {got:?}, want {want:?}",
                    );
                }
            }
        }
    }
}

#[test]
fn portable_camera3d_environment_effects_are_isolated_per_job_and_frame() {
    let Some(gpu) = acacia_gpu_test_support::gpu_or_skip(GpuDevice::new_with_backend_factory(
        None,
        &acacia_gpu_test_support::gpu_test_graphics_config(),
        "environment-effects-wgpu",
        Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )) else {
        return;
    };
    camera_effects_stay_in_their_own_jobs(&gpu);
}

#[test]
fn linked_camera3d_environment_effects_are_isolated_per_job_and_frame() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    camera_effects_stay_in_their_own_jobs(&gpu);
}
