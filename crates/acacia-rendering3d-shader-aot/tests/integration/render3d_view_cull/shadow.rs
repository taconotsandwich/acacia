use super::{
    Aabb3D, App, Arc, AssetId, Camera3D, CameraLens, FrameExecution, GpuDevice, InstanceData, InstanceRange, Mat4,
    MaterialId, MaterialStore, MeshRenderer, PbrMaterial, ProjectionType, Quat, StaticInstanceBatch,
    StaticInstanceBatches, StaticInstanceOwner, TextureStore, Vec3, Zeroable, build_app,
};
use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;

pub(super) fn check(gpu: GpuDevice) {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;

    use acacia_core::Frustum;
    use acacia_gpu::{BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool};
    use acacia_light3d::shadow::{LocalShadowKind, SPOT_MULTIVIEW_VIEWS, ShadowConfig, ShadowState};
    use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
    use acacia_material::shadow_feature::{AcaciaShadowFeature, ShadowDepthPipelineRes};
    use acacia_mesh::MeshVertexAttributes;
    use acacia_render::{MultiviewSupport, engine::RhiRenderGraph};
    use acacia_render3d::{DrawIndexedIndirectArgs, InstanceTable, LodIndex};

    let (mut app, shared_cube) = build_app(&gpu);
    app.world.resource_mut::<ShadowConfig>().cascade_count = 2;
    app.world.resource_mut::<ShadowConfig>().max_distance = 60.0;

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_projection_type(ProjectionType::Perspective)
            .with_aspect(1.0)
            .unwrap()
            .with_lens(
                CameraLens::default()
                    .with_field_of_view(std::f32::consts::FRAC_PI_2)
                    .with_near_clip(0.1)
                    .with_far_clip(120.0),
            )
            .unwrap(),
    );
    app.world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 2.0, -10.0), Quat::IDENTITY, Vec3::ONE),
    );

    let sun = app.world.spawn();
    app.world
        .add_component(sun, DirectionalLight3D::default().with_casts_shadows(true));
    app.world.add_component(
        sun,
        acacia_ecs::engine::world_transform_3d(
            glam::Vec3::ZERO,
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_4),
            glam::Vec3::ONE,
        ),
    );

    let point = app.world.spawn();
    app.world.add_component(
        point,
        PointLight3D::default()
            .with_range(25.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        point,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-4.0, 4.0, 4.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    let spot = app.world.spawn();
    app.world.add_component(
        spot,
        SpotLight3D::default()
            .with_range(30.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        spot,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, 6.0, 0.0),
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_4),
            Vec3::ONE,
        ),
    );

    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, PbrMaterial::default());

    let mut spawn_caster = |pos: Vec3, scale: f32, use_lod1: bool| -> acacia_core::Entity {
        let lod1_mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
            positions: vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0, 0.0]; 3],
            tangents: Vec::new(),
            colors: Vec::new(),
            uv_sets: Vec::new(),
            indices: vec![0, 1, 2],
            bounds: Aabb3D::new(Vector3::splat(-0.5), Vector3::splat(0.5)),
            vertex_format: MeshVertexAttributes::PositionNormalUV,
            lods: Vec::new(),
        });
        let filter = if use_lod1 {
            acacia_render3d::engine::mesh_filter_with_lod_meshes(
                acacia_render3d::engine::mesh_filter_from_handle(shared_cube.clone()),
                vec![acacia_shader_test_support::loaded(lod1_mesh)],
            )
        } else {
            acacia_render3d::engine::mesh_filter_from_handle(shared_cube.clone())
        };
        let entity = app.world.spawn();
        app.world.add_component(entity, filter);
        app.world.add_component(
            entity,
            MeshRenderer::default()
                .with_material(material.into())
                .with_shadow_casting_mode(acacia_core::ShadowCastingMode::On),
        );
        app.world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(pos, glam::Quat::IDENTITY, Vec3::splat(scale)),
        );
        if use_lod1 {
            app.world.add_component(entity, LodIndex(1));
        }
        entity
    };

    let in_local_and_sun = spawn_caster(Vec3::new(0.0, 0.0, 6.0), 2.0, false);
    let in_point_only = spawn_caster(Vec3::new(-6.0, 3.0, 5.0), 1.5, false);
    let far_away = spawn_caster(Vec3::new(5000.0, 5000.0, 5000.0), 1.0, false);
    let lod_caster = spawn_caster(Vec3::new(1.0, 0.0, 5.0), 1.5, true);
    let uncullable = spawn_caster(Vec3::new(-4000.0, -4000.0, -4000.0), 1.0, false);

    let static_pos = Vec3::new(-2.0, 0.0, 6.0);
    let static_owner = app.world.spawn();
    let static_model = Mat4::from_scale_rotation_translation(Vec3::splat(1.5), Quat::IDENTITY, static_pos);
    app.world.resource_mut::<StaticInstanceBatches>().insert(
        StaticInstanceOwner {
            entity: static_owner,
            key: 0,
        },
        vec![InstanceData {
            model_matrix: static_model.to_cols_array_2d(),
            entity_index: static_owner.index(),
            ..InstanceData::zeroed()
        }],
        vec![StaticInstanceBatch {
            mesh: shared_cube.clone(),
            runtime_mesh: None,
            material,
            range: InstanceRange { first: 0, count: 1 },
            bounds: Aabb3D::new(
                (static_pos - Vec3::ONE).to_script(),
                (static_pos + Vec3::ONE).to_script(),
            ),
            shadow_casting_mode: acacia_core::ShadowCastingMode::On,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );

    app.run_frame(FrameExecution::UpdateAndRender);

    // Confirm `lod_caster`'s LOD is stored in InstanceTable, mark `uncullable` with a negative radius,
    // and collect CPU reference records.
    let mut caster_records: Vec<(u32, Vec3, f32, u32)> = Vec::new();
    {
        let mut table = app.world.remove_resource::<InstanceTable>().unwrap();
        let uncullable_slot = table.slot_of(uncullable).expect("uncullable slot");
        let mut rec = *table.record(uncullable_slot);
        rec.bounds_radius = -1.0;
        table.write_range(uncullable_slot, &[rec]);
        let lod_slot = table.slot_of(lod_caster).expect("lod caster slot");
        assert_eq!(table.record(lod_slot).lod_level, 1);

        let mut uploads = app.world.remove_resource::<acacia_gpu::FrameUploadBatch>().unwrap();
        let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
        let mut bind_groups = app.world.remove_resource::<acacia_gpu::BindGroupStore>().unwrap();
        table
            .upload(&gpu, &mut buffers, &mut uploads, &mut bind_groups)
            .unwrap();
        uploads.submit(&gpu).unwrap();
        app.world.insert_resource(bind_groups);
        app.world.insert_resource(buffers);
        app.world.insert_resource(uploads);

        app.world
            .query_each::<(acacia_core::Entity, &MeshRenderer), acacia_ecs::Active, ()>(|(entity, renderer)| {
                if !acacia_core::engine::shadow_casting_mode_casts_shadows(renderer.shadow_casting_mode()) {
                    return;
                }
                if let Some(slot) = table.slot_of(entity) {
                    let rec = table.record(slot);
                    let index_count = if entity == lod_caster { 3 } else { 36 };
                    caster_records.push((
                        rec.entity_index,
                        Vec3::from(rec.bounds_center),
                        rec.bounds_radius,
                        index_count,
                    ));
                }
            });
        let batches = app.world.resource::<StaticInstanceBatches>();
        for draw in batches.draws() {
            if !acacia_core::engine::shadow_casting_mode_casts_shadows(draw.batch.shadow_casting_mode) {
                continue;
            }
            for slot in draw.instances().first..draw.instances().end() {
                let rec = table.record(slot);
                caster_records.push((rec.entity_index, Vec3::from(rec.bounds_center), rec.bounds_radius, 36));
            }
        }
        drop(batches);
        app.world.insert_resource(table);
    }

    assert!(caster_records.iter().any(|&(idx, ..)| idx == in_local_and_sun.index()));
    assert!(caster_records.iter().any(|&(idx, ..)| idx == in_point_only.index()));
    assert!(caster_records.iter().any(|&(idx, ..)| idx == far_away.index()));
    assert!(
        caster_records
            .iter()
            .any(|&(idx, .., ic)| idx == lod_caster.index() && ic == 3)
    );
    assert!(caster_records.iter().any(|&(idx, ..)| idx == static_owner.index()));
    assert!(
        caster_records
            .iter()
            .any(|&(idx, _, r, _)| idx == uncullable.index() && r < 0.0)
    );

    let cascade_vps: Vec<Mat4> = app
        .world
        .resource::<ShadowState>()
        .cascades
        .iter()
        .map(|c| c.view_proj)
        .collect();
    assert_eq!(cascade_vps.len(), 2);

    let batch_totals: BTreeSet<u32> = caster_records.iter().map(|&(_, _, _, ic)| ic).collect();
    let cpu_expected_for_views = |views: &[Mat4]| -> BTreeMap<u32, BTreeSet<u32>> {
        let frusta: Vec<Frustum> = views
            .iter()
            .map(|view| Frustum::from_view_proj(view.to_script()))
            .collect();
        let mut by_index_count: BTreeMap<u32, BTreeSet<u32>> =
            batch_totals.iter().map(|&ic| (ic, BTreeSet::new())).collect();
        for &(entity_index, center, radius, index_count) in &caster_records {
            let visible = radius <= 0.0 || frusta.iter().any(|f| f.contains_sphere(center.to_script(), radius));
            if visible {
                by_index_count.get_mut(&index_count).unwrap().insert(entity_index);
            }
        }
        by_index_count
    };

    let supports_first_instance = acacia_render3d::supports_indirect_first_instance(&gpu);
    let min_align = gpu.limits().min_storage_buffer_offset_alignment.max(1);
    let instance_stride = std::mem::size_of::<InstanceData>() as u32;
    let slice_align = if supports_first_instance {
        1
    } else {
        let mut a = min_align;
        let mut b = instance_stride;
        while b != 0 {
            let r = a % b;
            a = b;
            b = r;
        }
        (min_align / a) as usize
    };

    type CapturedShadowCull = (String, Vec<Mat4>, acacia_gpu::api::Buffer, acacia_gpu::api::Buffer);
    let verify_cull_keys = |app: &mut App, frame_scoped: bool, keys_and_views: Vec<(String, Vec<Mat4>)>| {
        let captured: Arc<Mutex<Vec<CapturedShadowCull>>> = Arc::default();
        let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
        let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
        let mut graph = if frame_scoped {
            RhiRenderGraph::frame_scoped(128, 128)
        } else {
            RhiRenderGraph::new(128, 128)
        };
        if frame_scoped {
            acacia_render::engine::run_feature_frame_passes(&AcaciaShadowFeature, &mut graph, &app.world);
        } else {
            acacia_render::engine::run_feature_passes(&AcaciaShadowFeature, &mut graph, &app.world);
            let has_cascades = graph.has_resource("shadow_cascades");
            graph.add_pass("observe_shadow_outputs", move |builder| {
                builder.read("shadow_atlas");
                if has_cascades {
                    builder.read("shadow_cascades");
                }
                builder.write_color("observed_shadows", acacia_rhi::TextureFormat::Rgba8Unorm);
            });
            graph.set_output("observed_shadows");
        }

        let captured_ref = Arc::clone(&captured);
        let keys_clone = keys_and_views.clone();
        graph.add_compute_pass("readback_shadow_cull", move |b| {
            let key_ids: Vec<_> = keys_clone
                .iter()
                .map(|(key, views)| {
                    let ind_id = b.read_buffer(&format!("shadow_cull_indirect_{key}"));
                    let inst_id = b.read_buffer(&format!("shadow_cull_instances_{key}"));
                    (key.clone(), views.clone(), ind_id, inst_id)
                })
                .collect();
            b.keep();
            b.set_compute_execute_with_world(move |_ctx, _world, res| {
                let mut out = captured_ref.lock().unwrap();
                for (key, views, ind_id, inst_id) in key_ids {
                    let ind_buf = res
                        .buffers
                        .get(res.allocations.buffer_handle(ind_id).unwrap())
                        .unwrap()
                        .clone();
                    let inst_buf = res
                        .buffers
                        .get(res.allocations.buffer_handle(inst_id).unwrap())
                        .unwrap()
                        .clone();
                    out.push((key, views, ind_buf, inst_buf));
                }
            });
        });

        graph
            .execute_with_world(
                &gpu,
                &mut TexturePool::new(),
                &mut BufferPool::new(),
                &mut textures,
                &mut buffers,
                &app.world.resource::<PipelineCache>(),
                &app.world.resource::<acacia_gpu::BindGroupStore>(),
                &app.world.resource::<SamplerCache>(),
                &app.world,
            )
            .expect("execute shadow cull graph");
        app.world.insert_resource(textures);
        app.world.insert_resource(buffers);

        let items = captured.lock().unwrap();
        assert_eq!(items.len(), keys_and_views.len());
        for (key, views, ind_buf, inst_buf) in items.iter() {
            let ind_bytes = pollster::block_on(gpu.read_buffer(ind_buf, 0..ind_buf.size(), None)).unwrap();
            let inst_bytes = pollster::block_on(gpu.read_buffer(inst_buf, 0..inst_buf.size(), None)).unwrap();
            let args: &[DrawIndexedIndirectArgs] = bytemuck::cast_slice(&ind_bytes);
            let compacted: &[InstanceData] = bytemuck::cast_slice(&inst_bytes);
            let expected = cpu_expected_for_views(views);
            assert!(!args.is_empty(), "{key}: indirect batch count");

            let mut gpu_by_index_count: BTreeMap<u32, BTreeSet<u32>> =
                batch_totals.iter().map(|&ic| (ic, BTreeSet::new())).collect();
            for (batch_idx, arg) in args.iter().enumerate() {
                let start = if supports_first_instance {
                    arg.first_instance as usize
                } else {
                    batch_idx * slice_align
                };
                let count = arg.instance_count as usize;
                let entities: BTreeSet<u32> = compacted[start..start + count]
                    .iter()
                    .map(|inst| inst.entity_index)
                    .collect();
                assert_eq!(entities.len(), count, "{key}: duplicate entity in compacted slice");
                gpu_by_index_count.entry(arg.index_count).or_default().extend(entities);
            }
            assert_eq!(
                gpu_by_index_count, expected,
                "{key}: GPU culled caster sets != CPU reference"
            );
            assert!(!gpu_by_index_count.values().any(|s| s.contains(&far_away.index())));
            assert!(gpu_by_index_count[&36].contains(&uncullable.index()));
        }
    };

    app.world.insert_resource(MultiviewSupport(0));
    verify_cull_keys(
        &mut app,
        false,
        vec![
            ("atlas_0".to_string(), vec![cascade_vps[0]]),
            ("atlas_1".to_string(), vec![cascade_vps[1]]),
        ],
    );

    if gpu.supports_multiview() && gpu.max_multiview_view_count() >= 2 {
        app.world.insert_resource(MultiviewSupport(2));
        verify_cull_keys(&mut app, false, vec![("cascades".to_string(), cascade_vps)]);
    }

    let (has_point_mv, has_spot_mv) = {
        let pipe = app.world.resource::<ShadowDepthPipelineRes>();
        (pipe.point_cube_pipeline.is_some(), pipe.spot_pipeline.is_some())
    };
    let local_shadows = app.world.resource::<ShadowState>().local_shadows.clone();
    assert!(!local_shadows.is_empty(), "fixture must produce point and spot shadows");
    if has_point_mv && has_spot_mv {
        let point_views: Vec<Mat4> = local_shadows
            .iter()
            .filter(|s| s.kind == LocalShadowKind::PointFace && s.point_cube_index == 0)
            .map(|s| s.view_proj)
            .collect();
        let spot_views: Vec<Mat4> = local_shadows
            .iter()
            .filter(|s| s.kind == LocalShadowKind::Spot && s.spot_array_index / SPOT_MULTIVIEW_VIEWS == 0)
            .map(|s| s.view_proj)
            .collect();
        verify_cull_keys(
            &mut app,
            true,
            vec![
                ("point_cube_0".to_string(), point_views),
                ("spot_window_0".to_string(), spot_views),
            ],
        );
    }

    let (saved_point_mv, saved_spot_mv) = {
        let mut pipe = app.world.resource_mut::<ShadowDepthPipelineRes>();
        (pipe.point_cube_pipeline.take(), pipe.spot_pipeline.take())
    };
    let mut layer_keys = Vec::new();
    for s in &local_shadows {
        let key = match s.kind {
            LocalShadowKind::PointFace => format!("shadow_point_cubes_layer_{}", s.point_cube_index * 6 + s.face_index),
            LocalShadowKind::Spot => format!("shadow_spot_array_layer_{}", s.spot_array_index),
        };
        layer_keys.push((key, vec![s.view_proj]));
    }
    verify_cull_keys(&mut app, true, layer_keys);
    {
        let mut pipe = app.world.resource_mut::<ShadowDepthPipelineRes>();
        pipe.point_cube_pipeline = saved_point_mv;
        pipe.spot_pipeline = saved_spot_mv;
    }
}
