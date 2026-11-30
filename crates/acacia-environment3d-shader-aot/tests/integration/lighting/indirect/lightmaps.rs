use std::path::Path;

use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{EnvironmentLighting, LightmapData, ProbeVolumeSample};
use acacia_material::{AlphaMode, PbrMaterial};
use acacia_mesh::{BoundingBox, primitives::cube_mesh};
use acacia_node::NodeInstanceSource;
use acacia_render::RenderingPath;
use acacia_render3d::{
    GlobalIllumination, IndirectDrawBuffer, InstanceData, InstanceRange, MeshFilter3D,
    MeshRenderer3D, StaticInstanceBatch, StaticInstanceBatches, StaticInstanceOwner,
};
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};

use crate::lighting::direct::scene::{LitScene, configs, shader_library};
use acacia_shader_test_support::loaded;

const UV: [f32; 2] = [0.375, 0.625];

fn samples() -> [ProbeVolumeSample; 4] {
    std::array::from_fn(|index| {
        let x = (index & 1) as f32;
        let y = (index >> 1) as f32;
        ProbeVolumeSample {
            l0: Vec3::new(0.2 + 0.1 * x + 0.05 * y, 0.5 + 0.2 * x * y, 1.0 + 0.3 * y),
            l1: [
                Vec3::new(0.1, 0.0, 0.2),
                Vec3::ZERO,
                Vec3::new(0.2, -0.1, 0.3),
            ],
            validity: 0.25 + 0.25 * x + 0.5 * y,
            sky_visibility: [0.0; 4],
        }
    })
}

fn expected(normal: Vec3) -> Vec3 {
    // At UV(.375,.625) of a2x2 image the four texel weights are (.1875,.0625,.5625,.1875).
    // Evaluate the original physical samples, independently of GPU half packing/addressing.
    let weights = [0.1875, 0.0625, 0.5625, 0.1875];
    let mut weighted = Vec3::ZERO;
    let mut coverage = 0.0;
    for (sample, weight) in samples().iter().zip(weights) {
        let accepted = sample.validity * weight;
        weighted += (sample.l0
            + sample.l1[0] * normal.x
            + sample.l1[1] * normal.y
            + sample.l1[2] * normal.z)
            * accepted;
        coverage += accepted;
    }
    assert!(coverage > 0.0 && coverage < 1.0);
    weighted / coverage
}

fn close(got: Vec3, physical: Vec3, exposure: f32, phase: &str) {
    let expected = physical * (0.96 * exposure);
    assert!(
        (got - expected).abs().max_element() < 0.012,
        "{phase}: got {got:?}, expected {expected:?}"
    );
}

fn check_lightmaps(gpu: &GpuDevice, role: &str) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.without_temporal_accumulation();
        scene.paint(PbrMaterial::default());
        let wall = scene.wall_entity();
        let mut mesh = cube_mesh();
        mesh.uv_sets.resize_with(2, Vec::new);
        mesh.uv_sets[1] = vec![UV; mesh.vertex_count()];
        scene
            .world_mut()
            .get_component_mut::<MeshFilter3D>(wall)
            .unwrap()
            .mesh = loaded(mesh);
        scene
            .world_mut()
            .get_component_mut::<MeshRenderer3D>(wall)
            .unwrap()
            .global_illumination = GlobalIllumination::Lightmap;

        let environment = crate::lighting::fixture::reflection_sky(gpu, Vec3::ZERO);
        let mut sh = [[0.0_f32; 4]; 9];
        sh[0] = [0.25, 0.5, 0.75, 0.0];
        gpu.write_buffer(&environment.sh, 0, bytemuck::cast_slice(&sh))
            .unwrap();
        scene.world_mut().insert_resource(environment);
        let positive = scene.render();
        close(
            positive.pixel(positive.width / 2, positive.height / 2),
            Vec3::new(0.25, 0.5, 0.75),
            positive.pre_exposure,
            "sky control",
        );
        scene.world_mut().remove_resource::<EnvironmentLighting>();
        let dark = scene.render();
        assert!(dark.pixel(dark.width / 2, dark.height / 2).max_element() < 0.0001);

        let source_path = "project://assets/lightmap-room.acacianode";
        let node = "133bc101-4553-4f56-a6bc-cb4dd3497ed1".parse().unwrap();
        let key = LightmapData::baked_path(Path::new(source_path), node)
            .to_string_lossy()
            .into_owned();
        let data = LightmapData::from_samples([2, 2], &samples()).unwrap();
        let (_, handles) = super::reflection_assets::packed_assets::<LightmapData>(
            &mut scene,
            source_path,
            &[key],
            &[data.encode().unwrap()],
            21,
        );
        assert_eq!(handles[0].get().as_deref(), Some(&data));
        NodeInstanceSource::register(scene.world_mut());
        scene.world_mut().add_component(
            wall,
            NodeInstanceSource {
                asset_id: None,
                source_path: source_path.into(),
                source_node: node,
                instance_root: wall,
            },
        );
        println!("li41 {role} {config}: sky/removal and typed lightmap load controls reached");
        let mapped = scene.render();
        close(
            mapped.pixel(mapped.width / 2, mapped.height / 2),
            expected(Vec3::Z),
            mapped.pre_exposure,
            "coverage-normalized lightmap",
        );

        scene.orient_receiver(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), u32::MAX);
        let rotated = scene.render();
        close(
            rotated.pixel(rotated.width / 2, rotated.height / 2),
            expected(Vec3::X),
            rotated.pre_exposure,
            "world-space first-order coefficient",
        );
        scene.orient_receiver(Quat::IDENTITY, u32::MAX);
        scene.set_exposure(2.0);
        let exposed = scene.render();
        assert!((exposed.pre_exposure / mapped.pre_exposure - 0.25).abs() < 0.0001);
        close(
            exposed.pixel(exposed.width / 2, exposed.height / 2),
            expected(Vec3::Z),
            exposed.pre_exposure,
            "one pre-exposure application",
        );
        scene.set_exposure(0.0);

        scene
            .world_mut()
            .get_component_mut::<MeshRenderer3D>(wall)
            .unwrap()
            .global_illumination = GlobalIllumination::ProbeVolumes;
        let ordinary = scene.render();
        assert!(
            ordinary
                .pixel(ordinary.width / 2, ordinary.height / 2)
                .max_element()
                < 0.0001
        );
        scene
            .world_mut()
            .get_component_mut::<MeshRenderer3D>(wall)
            .unwrap()
            .global_illumination = GlobalIllumination::Lightmap;
        scene
            .world_mut()
            .get_component_mut::<NodeInstanceSource>(wall)
            .unwrap()
            .source_node = "133bc101-4553-4f56-a6bc-cb4dd3497ed2".parse().unwrap();
        let missing = scene.render();
        assert!(
            missing
                .pixel(missing.width / 2, missing.height / 2)
                .max_element()
                < 0.0001
        );
        scene
            .world_mut()
            .get_component_mut::<NodeInstanceSource>(wall)
            .unwrap()
            .source_node = node;
        let recovery = scene.render();
        close(
            recovery.pixel(recovery.width / 2, recovery.height / 2),
            expected(Vec3::Z),
            recovery.pre_exposure,
            "missing asset recovery",
        );
        println!(
            "li41 {role} {config}: SH, fractional coverage, world normal, exposure, GI-mode and missing recovery reached"
        );

        let right_node = "133bc101-4553-4f56-a6bc-cb4dd3497ed3".parse().unwrap();
        let right_key = LightmapData::baked_path(Path::new(source_path), right_node)
            .to_string_lossy()
            .into_owned();
        let right_sample = ProbeVolumeSample {
            l0: Vec3::new(0.1, 0.3, 1.5),
            l1: [Vec3::ZERO; 3],
            validity: 1.0,
            sky_visibility: [0.0; 4],
        };
        let right_data = LightmapData::from_samples([1, 1], &[right_sample]).unwrap();
        let (_, right_handles) = super::reflection_assets::packed_assets::<LightmapData>(
            &mut scene,
            source_path,
            &[right_key],
            &[right_data.encode().unwrap()],
            22,
        );
        assert_eq!(right_handles[0].get().as_deref(), Some(&right_data));
        let renderer = scene
            .world_mut()
            .get_component::<MeshRenderer3D>(wall)
            .unwrap()
            .clone();
        let filter = scene
            .world_mut()
            .get_component::<MeshFilter3D>(wall)
            .unwrap()
            .clone();
        let transform = |x| GlobalTransform3D {
            position: Vec3::new(x, 0.0, -0.5),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(1.2, 4.0, 1.0),
        };
        *scene
            .world_mut()
            .get_component_mut::<GlobalTransform3D>(wall)
            .unwrap() = transform(-0.75);
        let right = scene.spawn(renderer.clone(), transform(0.75));
        scene.world_mut().add_component(right, filter);
        scene.world_mut().add_component(
            right,
            NodeInstanceSource {
                asset_id: None,
                source_path: source_path.into(),
                source_node: right_node,
                instance_root: right,
            },
        );
        assert_eq!(
            scene
                .world_mut()
                .get_component::<MeshRenderer3D>(right)
                .unwrap()
                .material,
            renderer.material
        );
        let split = scene.render();
        close(
            split.pixel(split.width / 4, split.height / 2),
            expected(Vec3::Z),
            split.pre_exposure,
            "shared material left instance",
        );
        close(
            split.pixel(split.width * 3 / 4, split.height / 2),
            right_sample.l0,
            split.pre_exposure,
            "shared material right instance",
        );
        scene
            .world_mut()
            .get_component_mut::<MeshRenderer3D>(right)
            .unwrap()
            .global_illumination = GlobalIllumination::ProbeVolumes;
        let changed = scene.render();
        close(
            changed.pixel(changed.width / 4, changed.height / 2),
            expected(Vec3::Z),
            changed.pre_exposure,
            "other instance preserved",
        );
        assert!(
            changed
                .pixel(changed.width * 3 / 4, changed.height / 2)
                .max_element()
                < 0.0001
        );
        println!("li41 {role} {config}: shared-material per-instance GI selection reached");
        scene
            .world_mut()
            .get_component_mut::<MeshRenderer3D>(right)
            .unwrap()
            .global_illumination = GlobalIllumination::Lightmap;
        if role == "portable"
            && config.path == RenderingPath::Forward
            && config.samples == 1
            && config.scale == 1.0
        {
            scene.paint(PbrMaterial {
                alpha_mode: AlphaMode::Blend,
                ..PbrMaterial::default()
            });
            let blended_material = scene
                .world_mut()
                .get_component::<MeshRenderer3D>(wall)
                .unwrap()
                .material;
            scene
                .world_mut()
                .get_component_mut::<MeshRenderer3D>(right)
                .unwrap()
                .material = blended_material;
            let saved_indirect = scene.world_mut().remove_resource::<IndirectDrawBuffer>();
            let blended = scene.render();
            assert!(
                scene
                    .world_mut()
                    .remove_resource::<IndirectDrawBuffer>()
                    .is_none()
            );
            {
                let lists = scene.world_mut().resource::<acacia_material::DrawLists>();
                assert_eq!(lists.transparent.len(), 2);
                assert!(
                    lists
                        .transparent
                        .iter()
                        .all(|draw| draw.indirect_args_offset.is_none())
                );
            }
            if let Some(indirect) = saved_indirect {
                scene.world_mut().insert_resource(indirect);
            }
            close(
                blended.pixel(blended.width / 4, blended.height / 2),
                expected(Vec3::Z),
                blended.pre_exposure,
                "blended shared-material left instance",
            );
            close(
                blended.pixel(blended.width * 3 / 4, blended.height / 2),
                right_sample.l0,
                blended.pre_exposure,
                "blended shared-material right instance",
            );
            for entity in [wall, right] {
                scene
                    .world_mut()
                    .get_component_mut::<MeshRenderer3D>(entity)
                    .unwrap()
                    .material = renderer.material;
            }
            println!(
                "li41 {role} {config}: actual direct blended shared-material per-instance GI selection reached"
            );
        }
        let static_mesh = scene
            .world_mut()
            .get_component::<MeshFilter3D>(wall)
            .unwrap()
            .mesh
            .clone();
        assert!(scene.world_mut().remove_component::<MeshFilter3D>(wall));
        assert!(scene.world_mut().remove_component::<MeshFilter3D>(right));
        let records = [(wall, 100.0), (wall, -0.75), (right, 0.75)].map(|(entity, x)| {
            let model = Mat4::from_scale_rotation_translation(
                Vec3::new(1.2, 4.0, 1.0),
                Quat::IDENTITY,
                Vec3::new(x, 0.0, -0.5),
            )
            .to_cols_array_2d();
            InstanceData {
                model_matrix: model,
                previous_model_matrix: model,
                entity_index: entity.index(),
                ..InstanceData::zeroed()
            }
        });
        scene
            .world_mut()
            .resource_mut::<StaticInstanceBatches>()
            .insert(
                StaticInstanceOwner {
                    entity: wall,
                    key: 41,
                },
                records.to_vec(),
                vec![StaticInstanceBatch {
                    mesh: static_mesh,
                    material: renderer.material,
                    range: InstanceRange { first: 1, count: 2 },
                    bounds: BoundingBox {
                        min: [-1.35, -2.0, -1.0],
                        max: [1.35, 2.0, 0.0],
                    },
                    casts_shadows: false,
                }],
            );
        let static_frame = scene.render();
        let lists = scene.world_mut().resource::<acacia_material::DrawLists>();
        let commands = &lists.gbuffer;
        assert_eq!(commands.len(), 1);
        assert!(
            commands[0].instances.is_some(),
            "only the actual static range may draw"
        );
        drop(lists);
        close(
            static_frame.pixel(static_frame.width / 4, static_frame.height / 2),
            expected(Vec3::Z),
            static_frame.pre_exposure,
            "static left GI",
        );
        close(
            static_frame.pixel(static_frame.width * 3 / 4, static_frame.height / 2),
            right_sample.l0,
            static_frame.pre_exposure,
            "static right GI",
        );
        scene
            .world_mut()
            .get_component_mut::<MeshRenderer3D>(right)
            .unwrap()
            .global_illumination = GlobalIllumination::ProbeVolumes;
        let static_changed = scene.render();
        close(
            static_changed.pixel(static_changed.width / 4, static_changed.height / 2),
            expected(Vec3::Z),
            static_changed.pre_exposure,
            "static other instance preserved",
        );
        assert!(
            static_changed
                .pixel(static_changed.width * 3 / 4, static_changed.height / 2)
                .max_element()
                < 0.0001
        );
        println!(
            "li41 {role} {config}: actual static range, per-record GI and same-buffer refresh reached"
        );
    }
}

#[test]
fn lightmaps_keep_direction_coverage_exposure_and_per_instance_selection() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_lightmaps(&gpu, "native");
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check_lightmaps(&gpu, "portable");
    }
}
