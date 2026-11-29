use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{EnvironmentLighting, ProbeVolume, ProbeVolumeData, ProbeVolumeSample};
use acacia_material::PbrMaterial;
use acacia_node::NodeInstanceSource;
use glam::Vec3;

use crate::lighting::direct::scene::{LitScene, configs, shader_library};

fn check_volume(gpu: &GpuDevice, role: &str) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial::default());
        let dark = scene.render();
        assert!(dark.pixel(dark.width / 2, dark.height / 2).max_element() < 0.0001);

        assert_eq!(
            scene
                .world_mut()
                .resource::<acacia_material::LightingGroup>()
                .lookup()
                .texture
                .format(),
            acacia_gpu::TextureFormat::Rgba16Float
        );
        let environment = crate::lighting::fixture::reflection_sky(gpu, Vec3::ZERO);
        let mut coefficients = [[0.0f32; 4]; 9];
        coefficients[0] = [0.5, 0.75, 1.0, 0.0];
        gpu.write_buffer(&environment.sh, 0, bytemuck::cast_slice(&coefficients))
            .unwrap();
        scene.world_mut().insert_resource(environment);
        let positive = scene.render();
        let expected = Vec3::new(0.5, 0.75, 1.0) * 0.96 * positive.pre_exposure;
        assert!(
            (positive.pixel(positive.width / 2, positive.height / 2) - expected)
                .abs()
                .max_element()
                < 0.012
        );
        scene.world_mut().remove_resource::<EnvironmentLighting>();
        let removed = scene.render();
        assert!(
            removed
                .pixel(removed.width / 2, removed.height / 2)
                .max_element()
                < 0.0001
        );
        println!("li33 {role} {config}: sky-positive and removal-black reached");

        let volume = ProbeVolume {
            size: Vec3::splat(8.0),
            spacing: 8.0,
            blend_distance: 0.0,
            ..Default::default()
        };
        let sample = ProbeVolumeSample {
            l0: Vec3::new(0.3, 0.8, 1.5),
            l1: [Vec3::ZERO, Vec3::ZERO, Vec3::new(0.1, -0.2, 0.5)],
            validity: 1.0,
            sky_visibility: [0.0; 4],
        };
        let data = ProbeVolumeData::from_samples(volume.probe_counts(), &[sample; 8]).unwrap();
        let source_path = "project://assets/volume-room.acacianode";
        let node = "aaeb805e-e015-423f-a99c-ae6869ac63b5".parse().unwrap();
        let key = ProbeVolumeData::baked_path(std::path::Path::new(source_path), node)
            .to_string_lossy()
            .into_owned();
        let (scene_id, handles) = super::reflection_assets::packed_assets::<ProbeVolumeData>(
            &mut scene,
            source_path,
            &[key],
            &[data.encode().unwrap()],
            18,
        );
        assert_eq!(handles[0].get().as_deref(), Some(&data));
        NodeInstanceSource::register(scene.world_mut());
        let entity = scene.spawn(volume, GlobalTransform3D::default());
        let source_by_id = config.samples == 4;
        scene.world_mut().add_component(
            entity,
            NodeInstanceSource {
                asset_id: source_by_id.then_some(scene_id),
                source_path: if source_by_id {
                    String::new()
                } else {
                    source_path.into()
                },
                source_node: node,
                instance_root: entity,
            },
        );
        println!(
            "li33 {role} {config}: canonical typed probe-volume asset loaded, path-by-id={source_by_id}"
        );
        let lit = scene.render();
        // The wall faces +Z: L0 + L1z is already irradiance divided by pi.
        let expected = Vec3::new(0.4, 0.6, 2.0) * 0.96 * lit.pre_exposure;
        let got = lit.pixel(lit.width / 2, lit.height / 2);
        assert!(
            (got - expected).abs().max_element() < 0.012,
            "{role} {config}: packed baked SH got {got:?}, expected {expected:?}"
        );
        println!("li33 {role} {config}: baked SH positive reached");
        scene.despawn(entity);
        let removed = scene.render();
        assert!(
            removed
                .pixel(removed.width / 2, removed.height / 2)
                .max_element()
                < 0.0001,
            "{role} {config}: removing the volume must remove its baked diffuse"
        );
        println!("li33 {role} {config}: volume removal-black reached");
    }
}

#[test]
fn probe_volume_baked_sh_lights_both_paths_and_removal_is_dark() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_volume(&gpu, "native");
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check_volume(&gpu, "portable");
    }
}

mod behavior;
