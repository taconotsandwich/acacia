mod history;
mod trace;

use super::reflection_assets::{packed_probes, solid};
use super::reflections::center;
use crate::lighting::direct::scene::{LitScene, configs, shader_library};
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{PointLight3D, ReflectionProbe};
use acacia_material::PbrMaterial;
use acacia_post::{SsrConfig, SsrTemporalState};
use acacia_render::{FrameTarget, RenderPipeline, ViewHistoryStore};
use glam::Vec3;

fn measured(scene: &mut LitScene) -> Vec3 {
    let result = center(scene);
    scene
        .world_mut()
        .resource::<FrameTarget>()
        .render_result()
        .unwrap();
    result
}

fn near(actual: Vec3, expected: Vec3, context: &str) {
    let tolerance = expected.abs() * 0.01 + Vec3::splat(0.002);
    assert!(
        (actual - expected).abs().cmple(tolerance).all(),
        "{context}: got {actual:?}, expected {expected:?}, tolerance {tolerance:?}"
    );
}

fn enabled(scene: &mut LitScene, value: bool) {
    assert!(
        scene
            .world_mut()
            .resource_mut::<RenderPipeline>()
            .set_feature_enabled("acacia::depth_copy", value)
    );
    assert!(
        scene
            .world_mut()
            .resource_mut::<RenderPipeline>()
            .set_feature_enabled("acacia::ssr", value)
    );
}

fn check_miss(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        println!("{config}: SSR miss reference setup begin");
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.add_ssr(SsrConfig {
            history_weight: 0.0,
            ..Default::default()
        });
        enabled(&mut scene, false);
        scene.paint(PbrMaterial {
            metallic: 0.0,
            roughness: 0.2,
            ..Default::default()
        });
        scene.spawn(
            PointLight3D {
                color: Vec3::X,
                intensity: 800.0,
                range: 10.0,
                casts_shadows: false,
                ..Default::default()
            },
            GlobalTransform3D {
                position: Vec3::new(2.0, 0.0, 2.0),
                ..Default::default()
            },
        );
        let direct = measured(&mut scene);
        assert!(
            direct.x > 0.5 && direct.y.abs() < 0.001 && direct.z.abs() < 0.001,
            "{config}: positive red direct-light control: {direct:?}"
        );
        let probes = packed_probes(&mut scene, vec![solid(Vec3::Z * 16.0)], false);
        let probe = probes[0].entity;
        let reference = measured(&mut scene);
        assert!(
            reference.z > 0.04,
            "{config}: positive catalog-backed blue specular control: {reference:?}"
        );
        near(
            Vec3::new(reference.x, reference.y, 0.0),
            direct,
            "adding a blue probe preserves the direct-light channel",
        );
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<ReflectionProbe>(probe, false)
        );
        near(
            measured(&mut scene),
            direct,
            "removing the probe removes only its specular channel",
        );
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<ReflectionProbe>(probe, true)
        );
        near(
            measured(&mut scene),
            reference,
            "restoring the probe restores the measured specular channel",
        );
        println!(
            "{config}: direct-light and catalog-probe add/remove controls completed: direct={direct:?}, combined={reference:?}"
        );

        // This camera-facing wall reflects toward the camera. No other geometry
        // lies on that ray, so screen-space tracing has no scene hit to replace
        // the catalog probe; the visible direct light must also remain intact.
        enabled(&mut scene, true);
        // Prime previous scene colour without requiring a cold view to allocate
        // reflection history before it has a source frame.
        let warmup = measured(&mut scene);
        println!("{config}: SSR source warmup completed: {warmup:?}");
        for frame in 0..4 {
            let actual = measured(&mut scene);
            let histories: Vec<_> = scene
                .world_mut()
                .resource::<ViewHistoryStore>()
                .states()
                .filter_map(|(_, state)| state.get::<SsrTemporalState>())
                .collect();
            assert_eq!(
                histories.len(),
                1,
                "{config}: the rendered view owns SSR state"
            );
            assert!(
                histories[0].history_texture().is_some(),
                "{config}: SSR actually populated its existing history texture"
            );
            println!("{config}: SSR frame{frame} graph/history completed: {actual:?}");
            near(
                actual,
                reference,
                "SSR miss must preserve direct lighting and catalog-probe specular",
            );
        }
    }
}

#[test]
fn ssr_misses_preserve_direct_light_and_catalog_probe_specular() {
    for (role, gpu) in [
        ("native", acacia_gpu_test_support::linked_gpu()),
        (
            "portable",
            crate::render3d_bindings::render3d::portable_gpu(),
        ),
    ]
    .into_iter()
    .filter_map(|(role, gpu)| gpu.map(|gpu| (role, gpu)))
    {
        println!("SSR miss backend role: {role}");
        check_miss(&gpu);
    }
}
