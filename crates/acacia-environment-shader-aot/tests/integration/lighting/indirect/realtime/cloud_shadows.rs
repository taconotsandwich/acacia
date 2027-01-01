use super::*;
use acacia_core::{Color, Vector2};
use acacia_environment::VolumetricClouds;
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_render::{AcaciaRenderer, FrameTarget};

fn qualify(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for (label, towards_sun, card_rotation, attenuates) in [
        ("oblique clear", Vec3::new(0.0, 0.8, -0.6), Quat::IDENTITY, false),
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
                PbrMaterial::default()
                    .with_base_color(acacia_core::Color::new(0.8, 0.8, 0.8, 1.0))
                    .with_roughness(1.0),
            );
            scene.spawn(
                DirectionalLight3D::default()
                    .with_atmosphere_light(AtmosphereLight::Primary)
                    .with_color(Color::GREEN)
                    .unwrap()
                    .with_intensity(1000.0)
                    .unwrap()
                    .with_casts_shadows(false),
                acacia_ecs::engine::world_transform_3d(
                    glam::Vec3::ZERO,
                    Quat::from_rotation_arc(Vec3::Z, -towards_sun),
                    glam::Vec3::ONE,
                ),
            );
            let cloud = scene.spawn(
                VolumetricClouds::default()
                    .with_coverage(1.0)
                    .unwrap()
                    .with_extinction(0.1)
                    .unwrap()
                    .with_scattering_albedo(0.0)
                    .unwrap()
                    .with_wind(Vector2::ZERO)
                    .unwrap()
                    .with_casts_shadows(false),
                WorldTransform3D::default(),
            );
            let _ = center(&mut scene);
            let uncaptured = center(&mut scene);
            assert!(
                uncaptured.max_element() < 0.01,
                "{config} ({label}): hidden PBR card requires a probe: {uncaptured:?}"
            );
            let entity = probe(&mut scene, ReflectionProbeUpdate::OnDemand, false);
            assert!(acacia_light3d::engine::request_reflection_probe_capture(
                scene.world_mut(),
                entity
            ));
            let clear = center(&mut scene);
            scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
            assert!(
                clear.is_finite() && clear.y > 1.0 && clear.x < 0.01 && clear.z < 0.01,
                "{config} ({label}): actual sunlit PBR capture positive: {clear:?}"
            );

            scene
                .world_mut()
                .get_component_mut::<VolumetricClouds>(cloud)
                .unwrap()
                .set_casts_shadows(true);
            scene
                .world_mut()
                .resource_mut::<AcaciaRenderer>()
                .add_feature(Box::new(super::controls::CaptureError));
            assert!(acacia_light3d::engine::request_reflection_probe_capture(
                scene.world_mut(),
                entity
            ));
            let _ = center(&mut scene);
            let error = scene.world_mut().resource::<FrameTarget>().render_result().unwrap_err();
            super::controls::assert_capture_orphan_error(&error, &format!("{config} ({label})"));
            assert!(
                scene
                    .world_mut()
                    .resource_mut::<AcaciaRenderer>()
                    .remove_feature("test::li26_capture_error")
            );

            // The failed attempt consumed no face or publication. Its OnDemand
            // request remains pending, so retry needs no second request.
            let shadowed = center(&mut scene);
            scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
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
            assert!(acacia_light3d::engine::request_reflection_probe_capture(
                scene.world_mut(),
                entity
            ));
            unchanged(
                center(&mut scene),
                shadowed,
                "a complete capture cannot recursively amplify its prior published cube",
            );
            scene.world_mut().resource::<FrameTarget>().render_result().unwrap();

            scene
                .world_mut()
                .get_component_mut::<VolumetricClouds>(cloud)
                .unwrap()
                .set_casts_shadows(false);
            unchanged(
                center(&mut scene),
                shadowed,
                "OnDemand keeps the prior complete captured cube",
            );
            assert!(acacia_light3d::engine::request_reflection_probe_capture(
                scene.world_mut(),
                entity
            ));
            let recovered = center(&mut scene);
            scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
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
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        qualify(&gpu);
    }
}
