//! Cloud extinction filters the primary sun, while local light is unchanged.

use acacia_core::{Color, Vector2};
use acacia_ecs::WorldTransform3D;
use acacia_environment::VolumetricClouds;
use acacia_gpu::GpuDevice;
use acacia_light3d::{AtmosphereLight, DirectionalLight3D, PointLight3D};
use acacia_material::PbrMaterial;
use acacia_render::{FrameRenderViews, FrameTarget};
use glam::{Quat, Vec3};

use super::probe::Frame;
use super::scene::{Config, LitScene, configs, shader_library};

fn check_filter(config: Config, clear: &Frame, shadowed: &Frame) {
    assert_eq!((clear.width, clear.height), (shadowed.width, shadowed.height));
    for (x, y) in [(clear.width / 2, clear.height / 2), (clear.width / 4, clear.height / 4)] {
        let lit = clear.pixel(x, y) / clear.pre_exposure;
        let dark = shadowed.pixel(x, y) / shadowed.pre_exposure;
        assert!(lit.is_finite() && dark.is_finite(), "{config}: finite HDR");
        assert_eq!(clear.rgba(x, y).w, 1.0, "{config}: lit foreground coverage");
        assert_eq!(shadowed.rgba(x, y).w, 1.0, "{config}: shadowed foreground coverage");
        assert!(
            lit.y > 10.0 && lit.z > 1.0,
            "{config}: positive sun/local light {lit:?}"
        );
        eprintln!("cloud-shadow {config} ({x},{y}): clear={lit:?} shadowed={dark:?}");
        assert!(
            dark.y < lit.y * 0.5,
            "{config}: opaque overcast must attenuate primary sunlight: {lit:?} -> {dark:?}"
        );
        assert!(
            (dark.z - lit.z).abs() <= 0.01 + lit.z * 0.01,
            "{config}: cloud cookie must preserve local blue light: {lit:?} -> {dark:?}"
        );
    }
}

#[track_caller]
fn check_recovery(config: Config, clear: &Frame, recovered: &Frame, stage: &str) {
    for (x, y) in [(clear.width / 2, clear.height / 2), (clear.width / 4, clear.height / 4)] {
        let expected = clear.pixel(x, y) / clear.pre_exposure;
        let actual = recovered.pixel(x, y) / recovered.pre_exposure;
        assert!(actual.is_finite(), "{config}: {stage}: finite recovery HDR");
        assert_eq!(recovered.rgba(x, y).w, 1.0, "{config}: {stage}: foreground coverage");
        assert!(
            actual.y > 10.0 && actual.z > 1.0,
            "{config}: {stage}: actual sun/local foreground required: {actual:?}"
        );
        assert!(
            (actual - expected)
                .abs()
                .cmple(Vec3::splat(0.01) + expected.abs() * 0.01)
                .all(),
            "{config}: {stage}: disabling cloud shadows restores the same fixed field: {actual:?} vs {expected:?}"
        );
    }
}

fn qualify(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.install_environment();
        scene.orient_receiver(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2), u32::MAX);
        scene.paint(
            PbrMaterial::default()
                .with_base_color(acacia_core::Color::new(0.8, 0.8, 0.8, 1.0))
                .with_roughness(1.0),
        );
        let sun = scene.spawn(
            DirectionalLight3D::default()
                .with_atmosphere_light(AtmosphereLight::Primary)
                .with_color(Color::GREEN)
                .unwrap()
                .with_intensity(1000.0)
                .unwrap()
                .with_casts_shadows(false),
            acacia_ecs::engine::world_transform_3d(
                glam::Vec3::ZERO,
                Quat::from_rotation_arc(Vec3::Z, Vec3::NEG_Y),
                glam::Vec3::ONE,
            ),
        );
        scene.spawn(
            PointLight3D::default()
                .with_color(Color::BLUE)
                .unwrap()
                .with_intensity(1000.0)
                .unwrap()
                .with_casts_shadows(false),
            acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 2.0, 0.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
        );
        let field = VolumetricClouds::default()
            .with_coverage(1.0)
            .with_extinction(0.1)
            .with_casts_shadows(false)
            .with_wind(Vector2::ZERO);
        acacia_environment::engine::validate_volumetric_clouds(&field).unwrap();
        let field = scene.spawn(field, WorldTransform3D::default());
        // Settle the initial cloud capture before comparing a fixed field.
        let _ = scene.render();
        let clear = scene.render();
        scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("positive cloud-shadow frame must render");
        scene
            .world_mut()
            .get_component_mut::<VolumetricClouds>(field)
            .unwrap()
            .set_casts_shadows(true);
        let shadowed = scene.render();
        scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("shadowed frame must render");
        check_filter(config, &clear, &shadowed);

        // Cloud shadows attenuate sunlight even when receive_shadows is false:
        // receive_shadows only suppresses shadow maps and screen-space contact shadows.
        let wall = scene.wall_entity();
        scene
            .world_mut()
            .get_component_mut::<acacia_render3d::MeshRenderer>(wall)
            .unwrap()
            .set_receive_shadows(false);
        let no_receive_shadowed = scene.render();
        scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("receive_shadows=false cloud-shadow frame must render");
        check_filter(config, &clear, &no_receive_shadowed);
        scene
            .world_mut()
            .get_component_mut::<acacia_render3d::MeshRenderer>(wall)
            .unwrap()
            .set_receive_shadows(true);

        scene
            .world_mut()
            .get_component_mut::<VolumetricClouds>(field)
            .unwrap()
            .set_casts_shadows(false);
        let recovered = scene.render();
        scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("disabled shadow frame must render");
        check_recovery(config, &clear, &recovered, "authored disabled recovery");

        if config.samples == 1 && config.scale == 1.0 {
            // The preceding authored recovery prepared real draws, instances and lights.
            let (retained_clear, uploaded_inverse) = scene.render_retained_default();
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .expect("retained default clear frame must render");
            let receiver = {
                let receivers = scene.world_mut().resource::<FrameRenderViews>();
                assert_eq!(receivers.0.len(), 1);
                receivers.0[0].clone()
            };
            assert!(receiver.camera_entity.is_none());
            assert!(receiver.zones.is_none());
            assert!(!receiver.capture);
            assert_eq!(
                receiver.inverse_view_projection, uploaded_inverse,
                "fallback coverage uses the exact retained upload"
            );
            assert_eq!(retained_clear.pre_exposure, 1.0);
            check_recovery(config, &clear, &retained_clear, "retained default clear");

            scene
                .world_mut()
                .get_component_mut::<VolumetricClouds>(field)
                .unwrap()
                .set_casts_shadows(true);
            let prepared_shadow = scene.render();
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .expect("authored shadow state prepares real draws and the selected sun");
            check_filter(config, &clear, &prepared_shadow);
            let (retained_shadow, _) = scene.render_retained_default();
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .expect("retained default shadow frame must render");
            assert_eq!(retained_shadow.pre_exposure, 1.0);
            check_filter(config, &retained_clear, &retained_shadow);

            scene
                .world_mut()
                .get_component_mut::<VolumetricClouds>(field)
                .unwrap()
                .set_casts_shadows(false);
            let prepared_recovered = scene.render();
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .expect("authored recovery prepares the neutral sun and real draws");
            check_recovery(
                config,
                &clear,
                &prepared_recovered,
                "authored retained-recovery preparation",
            );
            let (retained_recovered, _) = scene.render_retained_default();
            scene
                .world_mut()
                .resource::<FrameTarget>()
                .render_result()
                .expect("retained default recovery frame must render");
            assert_eq!(retained_recovered.pre_exposure, 1.0);
            check_recovery(
                config,
                &retained_clear,
                &retained_recovered,
                "retained default disabled recovery",
            );
        }

        // A required shared input failure is visible on the actual frame,
        // rather than turning a stale or neutral cache into reported success.
        scene
            .world_mut()
            .get_component_mut::<VolumetricClouds>(field)
            .unwrap()
            .set_casts_shadows(true);
        let shaders = scene
            .world_mut()
            .remove_resource::<acacia_shader::ShaderVariantCache>()
            .unwrap();
        let _ = scene.render();
        let failure = scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .unwrap_err();
        assert!(
            failure
                .to_string()
                .contains("cloud shadow shader library is unavailable"),
            "{failure}"
        );
        scene.world_mut().insert_resource(shaders);
        let _ = scene.render();
        scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("restoring the shared shader owner recovers the frame");

        assert!(
            scene
                .world_mut()
                .resource_mut::<acacia_render::AcaciaRenderer>()
                .set_feature_enabled("acacia::sky", false)
        );
        assert!(
            !acacia_render::frame_schedules_feature(scene.world_mut(), "acacia::sky"),
            "disabled-producer control must have no other scheduled sky pipeline"
        );
        let no_producer = scene.render();
        scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("disabled shared cloud producer remains a neutral successful output");
        for (x, y) in [(clear.width / 2, clear.height / 2), (clear.width / 4, clear.height / 4)] {
            let actual = no_producer.pixel(x, y) / no_producer.pre_exposure;
            let expected = clear.pixel(x, y) / clear.pre_exposure;
            assert!(
                (actual - expected)
                    .abs()
                    .cmple(Vec3::splat(0.01) + expected.abs() * 0.01)
                    .all(),
                "{config}: disabled producer cannot reuse old shadow metadata: {actual:?} vs {expected:?}"
            );
        }
        assert!(
            scene
                .world_mut()
                .resource_mut::<acacia_render::AcaciaRenderer>()
                .set_feature_enabled("acacia::sky", true)
        );

        assert!(
            scene
                .world_mut()
                .set_component_enabled::<DirectionalLight3D>(sun, false)
        );
        let no_sun = scene.render();
        scene
            .world_mut()
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("no selected sun is a successful neutral cloud-shadow output");
        let blue = no_sun.pixel(no_sun.width / 2, no_sun.height / 2).z / no_sun.pre_exposure;
        let expected = clear.pixel(clear.width / 2, clear.height / 2).z / clear.pre_exposure;
        assert!(blue > 1.0 && (blue - expected).abs() <= 0.01 + expected * 0.01);
    }
}

#[test]
fn cloud_shadows_filter_primary_sun_and_preserve_local_light() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        qualify(&gpu);
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        qualify(&gpu);
    }
}
