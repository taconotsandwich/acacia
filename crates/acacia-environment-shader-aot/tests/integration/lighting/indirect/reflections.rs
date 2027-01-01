use super::reflection_assets::{cube, packed_probes, solid};
use crate::lighting::direct::scene::{LitScene, configs, shader_library, wall_point};
use crate::lighting::fixture::{fill_sky, reflection_sky as sky};
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{EnvironmentLighting, ReflectionProbe, ReflectionProbeInfluence};
use acacia_material::PbrMaterial;
use glam::{Quat, Vec3};

pub(super) fn center(scene: &mut LitScene) -> Vec3 {
    let frame = scene.render();
    frame.pixel(frame.width / 2, frame.height / 2) / frame.pre_exposure
}

fn near(actual: Vec3, expected: Vec3, message: &str) {
    assert!(
        (actual - expected).abs().max_element() < 0.06,
        "{message}: got {actual:?}, expected {expected:?}"
    );
}

fn check_reflections(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial::default().with_metallic(1.0).with_roughness(0.1));
        assert!(center(&mut scene).max_element() < 0.0001);
        let probes = packed_probes(&mut scene, vec![solid(Vec3::new(0.0, 0.0, 4.0))], config.samples == 1);
        let probe = probes[0].entity;
        let got = center(&mut scene);
        assert!(
            got.z > 2.0 && got.x < 0.01 && got.y < 0.01,
            "{config}: a catalog-backed reflection probe lights the metal without a sky: {got:?}"
        );
        let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(probe).unwrap();
        *global = acacia_ecs::engine::world_transform_3d(
            Vec3::X * 20.0,
            global.rotation().to_glam(),
            global.scale().to_glam(),
        );
        near(
            center(&mut scene),
            Vec3::ZERO,
            "moving the influence away removes its reflection",
        );
        let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(probe).unwrap();
        *global =
            acacia_ecs::engine::world_transform_3d(Vec3::ZERO, global.rotation().to_glam(), global.scale().to_glam());
        near(
            center(&mut scene),
            got,
            "moving the influence back restores its reflection",
        );
        assert!(scene.world_mut().set_component_enabled::<ReflectionProbe>(probe, false));
        near(center(&mut scene), Vec3::ZERO, "disabled probes are absent");
        assert!(scene.world_mut().set_component_enabled::<ReflectionProbe>(probe, true));
        near(center(&mut scene), got, "enabled probes return");
        assert!(acacia_loader::engine::handle_reload_with(
            &probes[0].handle,
            solid(Vec3::new(4.0, 0.0, 0.0))
        ));
        let reloaded = center(&mut scene);
        near(
            reloaded,
            Vec3::new(got.z, 0.0, 0.0),
            "catalog asset reload replaces the baked radiance",
        );
        scene.despawn(probe);
        near(
            center(&mut scene),
            Vec3::ZERO,
            "removing a probe removes its reflection",
        );
    }
}

fn check_blending(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for mut config in configs() {
        // Exercise the shared unclustered fallback as well as compute-selected lists.
        config.clustered = config.samples == 1;
        let mut scene = LitScene::new(gpu, &shaders, config);
        // Influence weights are evaluated at the unjittered pixel center.
        scene.without_temporal_accumulation();
        scene.paint(PbrMaterial::default().with_metallic(1.0).with_roughness(0.1));
        scene.world_mut().insert_resource(sky(gpu, Vec3::new(0.0, 4.0, 0.0)));
        let green = center(&mut scene);
        let probes = packed_probes(
            &mut scene,
            vec![solid(Vec3::new(0.0, 0.0, 4.0)), solid(Vec3::new(4.0, 0.0, 0.0))],
            true,
        );
        let blue_entity = probes[0].entity;
        let red_entity = probes[1].entity;
        let blue = Vec3::new(0.0, 0.0, green.y);
        let red = Vec3::new(green.y, 0.0, 0.0);
        near(
            center(&mut scene),
            (blue + red) * 0.5,
            "equal-importance overlaps normalize their radiance",
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(red_entity)
            .unwrap()
            .set_importance(1);
        near(
            center(&mut scene),
            red,
            "higher-importance probes consume the overlap first",
        );
        scene.despawn(red_entity);
        let size = (64.0 * config.scale) as u32;
        let point = wall_point(size / 2, size / 2, size, size);
        let mut global = scene
            .world_mut()
            .get_component_mut::<WorldTransform3D>(blue_entity)
            .unwrap();
        *global = acacia_ecs::engine::world_transform_3d(
            point + Vec3::X * 1.5,
            global.rotation().to_glam(),
            global.scale().to_glam(),
        );
        for influence in [ReflectionProbeInfluence::Box, ReflectionProbeInfluence::Sphere] {
            let mut probe = scene
                .world_mut()
                .get_component_mut::<ReflectionProbe>(blue_entity)
                .unwrap();
            probe.set_influence(influence);
            probe.set_size(Vector3::splat(4.0)).unwrap();
            probe.set_radius(2.0).unwrap();
            probe.set_blend_distance(1.0).unwrap();
            near(
                center(&mut scene),
                (blue + green) * 0.5,
                "influence boundary blends into sky fallback",
            );
        }
        let texture = scene.world_mut().resource::<EnvironmentLighting>().cube.texture.clone();
        fill_sky(gpu, &texture, Vec3::new(4.0, 0.0, 0.0));
        near(
            center(&mut scene),
            (blue + red) * 0.5,
            "in-place sky updates reach layer zero in this frame",
        );
        scene.world_mut().remove_resource::<EnvironmentLighting>();
        near(
            center(&mut scene),
            blue * 0.5,
            "removing sky clears the fallback array layer",
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(blue_entity)
            .unwrap()
            .set_center((Vec3::X * 10.0).to_script())
            .unwrap();
        near(
            center(&mut scene),
            Vec3::ZERO,
            "local center offsets move the influence volume",
        );
    }
}

fn check_projection_and_mips(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial::default().with_metallic(1.0).with_roughness(0.1));
        let red = Vec3::new(4.0, 0.0, 0.0);
        let blue = Vec3::new(0.0, 0.0, 4.0);
        let probes = packed_probes(
            &mut scene,
            vec![cube(4, &[[red, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, blue, Vec3::ZERO]])],
            true,
        );
        let entity = probes[0].entity;
        let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(entity).unwrap();
        *global = acacia_ecs::engine::world_transform_3d(
            Vec3::new(-3.0, 0.0, 0.0),
            global.rotation().to_glam(),
            global.scale().to_glam(),
        );
        {
            let mut probe = scene.world_mut().get_component_mut::<ReflectionProbe>(entity).unwrap();
            probe.set_box_projection(false);
            probe.set_blend_distance(0.0).unwrap();
        }
        let uncorrected = scene.render();
        let x = uncorrected.width * 5 / 6;
        let y = uncorrected.height / 2;
        let before = uncorrected.pixel(x, y) / uncorrected.pre_exposure;
        assert!(
            before.z > 2.0 && before.x < 0.1,
            "{config}: ordinary reflection points at +Z: {before:?}"
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .set_box_projection(true);
        let projected = scene.render();
        let after = projected.pixel(x, y) / projected.pre_exposure;
        assert!(
            after.x > 2.0 && after.z < 0.1,
            "{config}: box projection points from capture origin to +X exit: {after:?}"
        );
        let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(entity).unwrap();
        *global = acacia_ecs::engine::world_transform_3d(
            global.position().to_glam(),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            global.scale().to_glam(),
        );
        let rotated = scene.render();
        near(
            rotated.pixel(x, y) / rotated.pre_exposure,
            after,
            "rotating a cubic influence preserves world-oriented captured radiance",
        );
        let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(entity).unwrap();
        *global =
            acacia_ecs::engine::world_transform_3d(Vec3::ZERO, global.rotation().to_glam(), global.scale().to_glam());
        assert!(acacia_loader::engine::handle_reload_with(
            &probes[0].handle,
            cube(4, &[[blue; 6], [Vec3::new(0.0, 4.0, 0.0); 6], [red; 6]])
        ));
        let smooth = center(&mut scene);
        assert!(
            smooth.z > smooth.x * 3.0,
            "{config}: smooth material reads the low-roughness source mip: {smooth:?}"
        );
        scene.paint(PbrMaterial::default().with_metallic(1.0).with_roughness(0.9));
        let rough = center(&mut scene);
        assert!(
            rough.x > rough.z * 3.0,
            "{config}: rough material reads the high-roughness source mip: {rough:?}"
        );
    }
}

fn each_device(check: fn(&GpuDevice)) {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check(&gpu);
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check(&gpu);
    }
}

#[test]
fn baked_reflection_probes_light_both_paths_from_catalog_assets() {
    each_device(check_reflections);
}
#[test]
fn reflection_influence_importance_and_sky_blend_at_each_pixel() {
    each_device(check_blending);
}
#[test]
fn reflection_box_projection_rotation_and_roughness_select_radiance() {
    each_device(check_projection_and_mips);
}
