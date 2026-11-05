use super::*;
use acacia_environment::VolumetricClouds;
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_render::{FrameTarget, RenderPipeline};

fn qualify(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for (label, towards_sun, card_rotation, attenuates) in [
        (
            "oblique clear",
            Vec3::new(0.0, 0.8, -0.6),
            Quat::IDENTITY,
            false,
        ),
        (
            "vertical shadow",
            Vec3::Y,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_4),
            true,
        ),
    ] {
        // The card's visible -Z face must also receive the selected sun.
        let normal = card_rotation * Vec3::NEG_Z;
        assert!(normal.dot(towards_sun) > 0.5 && normal.dot(Vec3::NEG_Z) > 0.5);
        for config in configs().filter(|config| config.samples == 1 && config.scale == 1.0) {
            let mut scene = runtime_scene(gpu, &shaders, config);
            scene.install_environment();
            let card = emitter(
                &mut scene,
                Vec3::Z * 6.0,
                card_rotation,
                Vec3::new(4.0, 4.0, 0.1),
                Vec3::ZERO,
            );
            scene.world_mut().resource_mut::<MaterialStore>().insert(
                card,
                PbrMaterial {
                    base_color: [0.8, 0.8, 0.8, 1.0],
                    roughness: 1.0,
                    ..Default::default()
                },
            );
            scene.spawn(
                DirectionalLight3D {
                    atmosphere_light: AtmosphereLight::Primary,
                    color: Vec3::Y,
                    intensity: 1000.0,
                    casts_shadows: false,
                    ..Default::default()
                },
                GlobalTransform3D {
                    rotation: Quat::from_rotation_arc(Vec3::Z, -towards_sun),
                    ..Default::default()
                },
            );
            let cloud = scene.spawn(
                VolumetricClouds {
                    coverage: 1.0,
                    extinction: 0.1,
                    scattering_albedo: 0.0,
                    wind: glam::Vec2::ZERO,
                    cast_shadows: false,
                    ..Default::default()
                },
                GlobalTransform3D::default(),
            );
            let _ = center(&mut scene);
            let uncaptured = center(&mut scene);
            assert!(
                uncaptured.max_element() < 0.01,
                "{config} ({label}): hidden PBR card requires a probe: {uncaptured:?}"
            );
            let entity = probe(&mut scene, ReflectionProbeUpdate::OnDemand, false);
            assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
            let clear = center(&mut scene);
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .unwrap();
            assert!(
                clear.is_finite() && clear.y > 1.0 && clear.x < 0.01 && clear.z < 0.01,
                "{config} ({label}): actual sunlit PBR capture positive: {clear:?}"
            );

            scene
                .world_mut()
                .get_component_mut::<VolumetricClouds>(cloud)
                .unwrap()
                .cast_shadows = true;
            scene
                .world_mut()
                .resource_mut::<RenderPipeline>()
                .add_feature(Box::new(super::controls::CaptureError));
            assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
            let _ = center(&mut scene);
            let error = scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .unwrap_err();
            assert!(
                error.contains("li26_capture_orphan"),
                "{config} ({label}): {error}"
            );
            assert!(
                scene
                    .world_mut()
                    .resource_mut::<RenderPipeline>()
                    .remove_feature("test::li26_capture_error")
            );

            // The failed attempt consumed no face or publication. Its OnDemand
            // request remains pending, so retry needs no second request.
            let shadowed = center(&mut scene);
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .unwrap();
            if attenuates {
                assert!(
                    shadowed.is_finite() && shadowed.y < clear.y * 0.5,
                    "{config} ({label}): the same cloud field must attenuate PBR inside actual probe faces: {clear:?} to {shadowed:?}"
                );
            } else {
                unchanged(
                    shadowed,
                    clear,
                    "the independently refined oblique corridor is clear and preserves captured sunlight",
                );
            }
            assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
            unchanged(
                center(&mut scene),
                shadowed,
                "a complete capture cannot recursively amplify its prior published cube",
            );
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .unwrap();

            scene
                .world_mut()
                .get_component_mut::<VolumetricClouds>(cloud)
                .unwrap()
                .cast_shadows = false;
            unchanged(
                center(&mut scene),
                shadowed,
                "OnDemand keeps the prior complete captured cube",
            );
            assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
            let recovered = center(&mut scene);
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .unwrap();
            unchanged(
                recovered,
                clear,
                "explicit refresh removes only the disabled cloud-shadow modulation",
            );
        }
    }
}

#[test]
fn cloud_shadows_reach_pbr_probe_faces_and_preserve_pending_failure_and_on_demand_publication() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        crate::render3d_bindings::render3d::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        qualify(&gpu);
    }
}
