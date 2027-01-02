use acacia_core::engine::EntityBits;
use acacia_core::{Aabb3D, AlphaMode, Vector3};
use std::path::Path;

use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{EnvironmentLighting, LightmapData, ProbeVolumeSample};
use acacia_material::PbrMaterial;
use acacia_mesh::primitives::cube_mesh;
use acacia_node::NodeInstanceSource;
use acacia_render::RenderingPath;
use acacia_render3d::{
    GlobalIllumination, IndirectDrawBuffer, InstanceData, InstanceRange, MeshFilter, MeshRenderer, StaticInstanceBatch,
    StaticInstanceBatches, StaticInstanceOwner,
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
            l1: [Vec3::new(0.1, 0.0, 0.2), Vec3::ZERO, Vec3::new(0.2, -0.1, 0.3)],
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
        weighted +=
            (sample.l0 + sample.l1[0] * normal.x + sample.l1[1] * normal.y + sample.l1[2] * normal.z) * accepted;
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
        let count = mesh.vertex_count();
        let uv_sets = acacia_mesh::engine::uv_sets_mut(&mut mesh);
        uv_sets.resize_with(2, Vec::new);
        uv_sets[1] = vec![UV; count];
        acacia_render3d::engine::mesh_filter_set_handle(
            &mut scene.world_mut().get_component_mut::<MeshFilter>(wall).unwrap(),
            loaded(mesh),
        );
        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut scene.world_mut().get_component_mut::<MeshRenderer>(wall).unwrap(),
            GlobalIllumination::Lightmap,
        );

        let environment = crate::lighting::fixture::reflection_sky(gpu, Vec3::ZERO);
        let mut sh = [[0.0_f32; 4]; 9];
        sh[0] = [0.25, 0.5, 0.75, 0.0];
        gpu.write_buffer(&environment.sh, 0, bytemuck::cast_slice(&sh)).unwrap();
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
        let data = acacia_light3d::engine::lightmap_data_from_samples([2, 2], &samples()).unwrap();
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

        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut scene.world_mut().get_component_mut::<MeshRenderer>(wall).unwrap(),
            GlobalIllumination::ProbeVolumes,
        );
        let ordinary = scene.render();
        assert!(ordinary.pixel(ordinary.width / 2, ordinary.height / 2).max_element() < 0.0001);
        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut scene.world_mut().get_component_mut::<MeshRenderer>(wall).unwrap(),
            GlobalIllumination::Lightmap,
        );
        scene
            .world_mut()
            .get_component_mut::<NodeInstanceSource>(wall)
            .unwrap()
            .source_node = "133bc101-4553-4f56-a6bc-cb4dd3497ed2".parse().unwrap();
        let missing = scene.render();
        assert!(missing.pixel(missing.width / 2, missing.height / 2).max_element() < 0.0001);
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
        let right_data = acacia_light3d::engine::lightmap_data_from_samples([1, 1], &[right_sample]).unwrap();
        let (_, right_handles) = super::reflection_assets::packed_assets::<LightmapData>(
            &mut scene,
            source_path,
            &[right_key],
            &[right_data.encode().unwrap()],
            22,
        );
        assert_eq!(right_handles[0].get().as_deref(), Some(&right_data));
        let renderer = scene.world_mut().get_component::<MeshRenderer>(wall).unwrap().clone();
        let filter = scene.world_mut().get_component::<MeshFilter>(wall).unwrap().clone();
        let transform = |x| {
            acacia_ecs::engine::world_transform_3d(Vec3::new(x, 0.0, -0.5), Quat::IDENTITY, Vec3::new(1.2, 4.0, 1.0))
        };
        *scene.world_mut().get_component_mut::<WorldTransform3D>(wall).unwrap() = transform(-0.75);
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
                .get_component::<MeshRenderer>(right)
                .unwrap()
                .material(),
            renderer.material()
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
        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut scene.world_mut().get_component_mut::<MeshRenderer>(right).unwrap(),
            GlobalIllumination::ProbeVolumes,
        );
        let changed = scene.render();
        close(
            changed.pixel(changed.width / 4, changed.height / 2),
            expected(Vec3::Z),
            changed.pre_exposure,
            "other instance preserved",
        );
        assert!(changed.pixel(changed.width * 3 / 4, changed.height / 2).max_element() < 0.0001);
        println!("li41 {role} {config}: shared-material per-instance GI selection reached");
        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut scene.world_mut().get_component_mut::<MeshRenderer>(right).unwrap(),
            GlobalIllumination::Lightmap,
        );
        if role == "portable" && config.path == RenderingPath::Forward && config.samples == 1 && config.scale == 1.0 {
            scene.paint(PbrMaterial::default().with_alpha_mode(AlphaMode::Blend));
            let blended_material = scene
                .world_mut()
                .get_component::<MeshRenderer>(wall)
                .unwrap()
                .material();
            scene
                .world_mut()
                .get_component_mut::<MeshRenderer>(right)
                .unwrap()
                .set_material(blended_material);
            let saved_indirect = scene.world_mut().remove_resource::<IndirectDrawBuffer>();
            let blended = scene.render();
            assert!(scene.world_mut().remove_resource::<IndirectDrawBuffer>().is_none());
            {
                let lists = scene.world_mut().resource::<acacia_material::DrawLists>();
                assert_eq!(lists.transparent.len(), 2);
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
                    .get_component_mut::<MeshRenderer>(entity)
                    .unwrap()
                    .set_material(renderer.material());
            }
            println!("li41 {role} {config}: actual direct blended shared-material per-instance GI selection reached");
        }
        let static_mesh =
            acacia_render3d::engine::mesh_filter_handle(&scene.world_mut().get_component::<MeshFilter>(wall).unwrap())
                .clone();
        assert!(scene.world_mut().remove_component::<MeshFilter>(wall));
        assert!(scene.world_mut().remove_component::<MeshFilter>(right));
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
        scene.world_mut().resource_mut::<StaticInstanceBatches>().insert(
            StaticInstanceOwner { entity: wall, key: 41 },
            records.to_vec(),
            vec![StaticInstanceBatch {
                mesh: static_mesh,
                runtime_mesh: None,
                material: renderer.material(),
                range: InstanceRange { first: 1, count: 2 },
                bounds: Aabb3D::new(Vector3::new(-1.35, -2.0, -1.0), Vector3::new(1.35, 2.0, 0.0)),
                shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
                sort_layer: Default::default(),
                sort_order: Default::default(),
                moving: false,
            }],
        );
        let static_frame = scene.render();
        let lists = scene.world_mut().resource::<acacia_material::DrawLists>();
        let commands = &lists.gbuffer;
        assert_eq!(commands.len(), 1);
        assert!(commands[0].instances.is_some(), "only the actual static range may draw");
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
        acacia_render3d::engine::set_mesh_renderer_global_illumination(
            &mut scene.world_mut().get_component_mut::<MeshRenderer>(right).unwrap(),
            GlobalIllumination::ProbeVolumes,
        );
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
        println!("li41 {role} {config}: actual static range, per-record GI and same-buffer refresh reached");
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

#[test]
fn deferred_lod_crossfade_keeps_non_uv1_level_out_of_lightmap() {
    use acacia_render3d::{Camera3D, LodCrossfade, LodIndex, ProjectionType};

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let config = crate::lighting::direct::scene::Config {
        path: RenderingPath::Deferred,
        samples: 1,
        scale: 1.0,
        clustered: true,
    };
    let mut scene = LitScene::new(&gpu, &shaders, config);
    scene.without_temporal_accumulation();
    scene.paint(PbrMaterial::default());

    // Orthographic camera keeps explicit LodIndex/LodCrossfade untouched by lod_select_system.
    let mut camera = None;
    scene
        .world_mut()
        .query_each::<(acacia_ecs::Entity, &Camera3D), acacia_ecs::Active, ()>(|(e, _)| {
            camera = Some(e);
        });
    let camera = camera.expect("camera exists");
    let perspective = scene
        .world_mut()
        .get_component::<Camera3D>(camera)
        .unwrap()
        .projection_type();
    scene
        .world_mut()
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_projection_type(ProjectionType::Orthographic {
            left: -1.5,
            right: 1.5,
            bottom: -1.5,
            top: 1.5,
        });

    let wall = scene.wall_entity();
    let mut lod0 = cube_mesh();
    let count = lod0.vertex_count();
    let uv_sets = acacia_mesh::engine::uv_sets_mut(&mut lod0);
    uv_sets.resize_with(2, Vec::new);
    uv_sets[1] = vec![UV; count];
    let lod1_no_uv1 = cube_mesh();
    let filter = acacia_render3d::engine::mesh_filter_with_lod_meshes(
        acacia_render3d::engine::mesh_filter_from_handle(loaded(lod0)),
        vec![loaded(lod1_no_uv1)],
    );
    scene.world_mut().insert(wall, filter);
    acacia_render3d::engine::set_mesh_renderer_global_illumination(
        &mut scene.world_mut().get_component_mut::<MeshRenderer>(wall).unwrap(),
        GlobalIllumination::Lightmap,
    );

    let source_path = "project://assets/lightmap-lod-blend.acacianode";
    let node = "133bc101-4553-4f56-a6bc-cb4dd3497ed9".parse().unwrap();
    let key = LightmapData::baked_path(Path::new(source_path), node)
        .to_string_lossy()
        .into_owned();
    let data = acacia_light3d::engine::lightmap_data_from_samples([2, 2], &samples()).unwrap();
    let _ = super::reflection_assets::packed_assets::<LightmapData>(
        &mut scene,
        source_path,
        &[key],
        &[data.encode().unwrap()],
        23,
    );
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

    // Frame 1: steady LOD0 with UV1 writes the entity's lightmap row into InstanceTable.
    let steady = scene.render();
    close(
        steady.pixel(steady.width / 2, steady.height / 2),
        expected(Vec3::Z),
        steady.pre_exposure,
        "steady LOD0 with UV1",
    );

    // Frame 2: blend 50% between LOD0 (with UV1) and LOD1 (without UV1).
    scene.world_mut().insert(wall, LodIndex(0));
    scene.world_mut().insert(wall, LodCrossfade(0.5));

    let check_blend = |frame: &crate::lighting::direct::probe::Frame, label: &str| {
        let want_lit = expected(Vec3::Z) * (0.96 * frame.pre_exposure);
        let mut lit_count = 0usize;
        let mut dark_count = 0usize;
        for y in 16..48 {
            for x in 16..48 {
                let p = frame.pixel(x, y);
                if p.max_element() < 1e-4 {
                    dark_count += 1;
                } else {
                    assert!(
                        (p - want_lit).abs().max_element() < 0.012,
                        "{label}: pixel ({x},{y}) = {p:?} is neither dark nor LOD0 ({want_lit:?})"
                    );
                    lit_count += 1;
                }
            }
        }
        assert!(
            lit_count > 100 && dark_count > 100,
            "{label}: expected both LOD0 ({lit_count}) and dark LOD1 ({dark_count}) pixels"
        );
    };

    // Camera path runs PreRender and renders the blending entity.
    let blended = scene.render();
    check_blend(&blended, "deferred camera LOD crossfade");

    // Exercise the retained path where the crossfade slot in InstanceTable
    // carries the entity's lightmap row while opaque_compact.wgsl zeroes
    // gi_index for the non-UV1 LOD1 draw.
    let crossfade_slot = scene
        .world_mut()
        .resource::<acacia_render3d::InstanceTable>()
        .crossfade_slot_of(wall)
        .expect("wall crossfade slot");
    scene
        .world_mut()
        .resource_mut::<acacia_render3d::InstanceTable>()
        .set_gi(crossfade_slot, 1);
    acacia_render3d::upload_static_instance_batches_system(scene.world_mut());
    let mut uploads = scene
        .world_mut()
        .remove_resource::<acacia_gpu::FrameUploadBatch>()
        .unwrap();
    {
        let gpu_res = scene.world_mut().resource::<GpuDevice>();
        uploads.submit(&gpu_res).unwrap();
    }
    scene.world_mut().insert_resource(uploads);
    scene
        .world_mut()
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_projection_type(perspective);
    let (retained, _) = scene.render_retained_default();
    check_blend(
        &retained,
        "deferred retained LOD crossfade with non-zero table gi_index",
    );
}
