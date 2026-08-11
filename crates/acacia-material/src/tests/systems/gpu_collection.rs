use super::*;

#[test]
fn prepare_instance_table_billboard_collection_and_finalize_draws_work_on_gpu() {
    use acacia_core::AssetId;
    use acacia_ecs::{IntoSystem, System};
    use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch, SamplerCache, TextureStore};
    use acacia_render3d::{create_instance_table_layout, install_instance_table, sync_instance_table};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<RenderLayers>("RenderLayers");

    let mut bind_groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let defaults = DefaultMaterialBindGroups {
        empty: acacia_gpu::GpuBindGroupId::PLACEHOLDER,
        camera_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
        empty_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
        unlit: GpuBindGroupId::PLACEHOLDER,
        lit: GpuBindGroupId::PLACEHOLDER,
        pbr: GpuBindGroupId::PLACEHOLDER,
        stylized: GpuBindGroupId::PLACEHOLDER,
        unlit_layout: crate::UnlitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        lit_layout: crate::LitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        pbr_layout: crate::PbrMaterial::bind_group_layout(&gpu, &mut bind_groups),
        stylized_layout: crate::StylizedMaterial::bind_group_layout(&gpu, &mut bind_groups),
        model_layout: create_instance_table_layout(&gpu, &mut bind_groups),
        white_texture: crate::create_white_fallback_texture(&gpu, &mut textures),
        material_sampler: acacia_gpu::GpuSamplerId::PLACEHOLDER,
    };

    let mat_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(mat_id, crate::UnlitMaterial::default());

    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, WorldTransform3D::identity());

    let billboard = world.spawn();
    world.add_component(
        billboard,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 4.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    world.add_component(
        billboard,
        BillboardRenderer::default()
            .with_material(mat_id)
            .with_size(Vec2::new(1.0, 1.0)),
    );

    let mut visibility = VisibilityBitset3D::new();
    visibility.set(billboard.index(), true);

    install_instance_table(&mut world);
    sync_instance_table(&mut world);

    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(SamplerCache::new());
    world.insert_resource(MeshGpuStore::new());
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(defaults);
    world.insert_resource(materials);
    world.insert_resource(AuthoredMaterialGpuStore::new());
    world.insert_resource(AuthoredMaterialStore::new());
    world.insert_resource(visibility);
    world.insert_resource(DrawLists::new());
    world.insert_resource(crate::shadow_feature::ShadowCasters::default());
    world.insert_resource(BillboardQuadGpuMesh::new());
    world.insert_resource(acacia_render3d::StaticInstanceBatches::new());

    assert!(world.resource::<InstanceTable>().buffer().is_none());
    let mut init_sys = prepare_instance_table.into_system();
    init_sys.initialize(&mut world);
    init_sys.run(&mut world);
    assert!(world.resource::<InstanceTable>().buffer().is_some());
    assert!(world.resource::<InstanceTable>().bind_group().is_some());

    let cam_data = make_camera();
    let job = CameraRenderJob {
        entity: camera,
        settings: camera_settings(&world, camera, &cam_data),
        camera: cam_data,
        transform: WorldTransform3D::identity(),
        zone_query: None,
        zone_anchor: None,
        is_main: true,
    };
    assert!(camera_collection::collect_draw_lists_for_camera(&mut world, &job));
    let (cmd_crossfade, cmd_moving, cmd_radius, cmd_matrix) = {
        let lists = world.resource::<DrawLists>();
        let cmd = lists
            .unlit
            .iter()
            .find(|cmd| cmd.entity_index == billboard.index())
            .expect("billboard command collected");
        (cmd.crossfade, cmd.moving, cmd.bounds_radius, cmd.model_matrix)
    };
    assert!(!cmd_crossfade);
    assert!(!cmd_moving);

    let slot = world
        .resource::<InstanceTable>()
        .slot_of(billboard)
        .expect("billboard slot");
    let record = *world.resource::<InstanceTable>().record(slot);
    assert_eq!(record.flags, acacia_render3d::INSTANCE_FLAG_BILLBOARD);
    assert_eq!(cmd_radius, record.bounds_radius);
    assert_eq!(cmd_matrix, Mat4::from_cols_array_2d(&record.model_matrix));

    // Initial upload flushes the table; subsequent camera orbits queue zero billboard writes.
    camera_preparation::finalize_camera_draws(&mut world);
    assert_eq!(world.resource::<InstanceTable>().pending_upload_count(), 0);

    let orbited_job = CameraRenderJob {
        transform: acacia_ecs::engine::world_transform_3d(
            Vec3::new(1.5, -0.5, -1.0),
            Quat::from_rotation_y(-0.25),
            Vec3::ONE,
        ),
        ..job.clone()
    };
    assert!(camera_collection::collect_draw_lists_for_camera(
        &mut world,
        &orbited_job
    ));
    assert_eq!(
        world.resource::<InstanceTable>().pending_upload_count(),
        0,
        "camera motion must not rewrite billboard records in the instance table"
    );

    world.resource_mut::<InstanceTable>().set_gi(slot, 3);
    assert!(world.resource::<InstanceTable>().pending_upload_count() > 0);
    camera_preparation::finalize_camera_draws(&mut world);
    assert_eq!(world.resource::<InstanceTable>().pending_upload_count(), 0);

    assert!(!collection::skinned_moving(false, false));
    assert!(collection::skinned_moving(true, false));
    assert!(collection::skinned_moving(false, true));
}

#[test]
fn collect_skinned_entity_builds_draw_command_and_override() {
    use acacia_core::AssetId;
    use acacia_ecs::{IntoSystem, System};
    use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch, SamplerCache, TextureStore};
    use acacia_render3d::{create_instance_table_layout, install_instance_table, sync_instance_table};

    let Some(gpu) = acacia_gpu_test_support::gpu_or_skip(acacia_gpu::GpuDevice::new_with_backend_factory(
        None,
        &acacia_gpu_test_support::gpu_test_graphics_config(),
        "skinned-collection-wgpu",
        std::sync::Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )) else {
        return;
    };
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<RenderLayers>("RenderLayers");

    let mut bind_groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let defaults = DefaultMaterialBindGroups {
        empty: acacia_gpu::GpuBindGroupId::PLACEHOLDER,
        camera_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
        empty_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
        unlit: GpuBindGroupId::PLACEHOLDER,
        lit: GpuBindGroupId::PLACEHOLDER,
        pbr: GpuBindGroupId::PLACEHOLDER,
        stylized: GpuBindGroupId::PLACEHOLDER,
        unlit_layout: crate::UnlitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        lit_layout: crate::LitMaterial::bind_group_layout(&gpu, &mut bind_groups),
        pbr_layout: crate::PbrMaterial::bind_group_layout(&gpu, &mut bind_groups),
        stylized_layout: crate::StylizedMaterial::bind_group_layout(&gpu, &mut bind_groups),
        model_layout: create_instance_table_layout(&gpu, &mut bind_groups),
        white_texture: crate::create_white_fallback_texture(&gpu, &mut textures),
        material_sampler: acacia_gpu::GpuSamplerId::PLACEHOLDER,
    };

    let mat_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(mat_id, crate::UnlitMaterial::default());

    let camera = world.spawn();
    world.add_component(camera, make_camera());
    world.add_component(camera, WorldTransform3D::identity());

    let skinned = world.spawn();
    world.add_component(skinned, WorldTransform3D::identity());
    world.add_component(
        skinned,
        acacia_render3d::engine::mesh_filter_from_handle(loaded_mesh_handle(3)),
    );
    world.add_component(skinned, MeshRenderer::default().with_material(mat_id));
    let mut skinned_renderer = SkinnedMeshRenderer::default();
    skinned_renderer.set_skinning(
        vec![Mat4::IDENTITY],
        acacia_core::SkinInfluences::new(vec![1], vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }]).unwrap(),
    );
    world.add_component(skinned, skinned_renderer.clone());

    // Skinned entities whose one-vertex base mesh of three indices has one
    // LOD entry: `source_vertices` mapping `level_mesh` onto the base mesh.
    let spawn_leveled = |world: &mut World,
                         level: u8,
                         source_vertices: Vec<u32>,
                         level_mesh: acacia_loader::Handle<acacia_mesh::Mesh>,
                         renderer: &SkinnedMeshRenderer| {
        let base = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
            positions: vec![[0.0, 0.0, 0.0]],
            indices: vec![0; 3],
            lods: vec![acacia_mesh::LodLevel {
                mesh: acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData::default()),
                screen_threshold: 0.5,
                source_vertices,
            }],
            ..Default::default()
        });
        let entity = world.spawn();
        world.add_component(entity, WorldTransform3D::identity());
        world.add_component(
            entity,
            acacia_render3d::engine::mesh_filter_with_lod_meshes(
                acacia_render3d::engine::mesh_filter_from_handle(fixtures::loaded_handle(base)),
                vec![level_mesh],
            ),
        );
        world.add_component(entity, MeshRenderer::default().with_material(mat_id));
        world.add_component(entity, renderer.clone());
        world.add_component(entity, LodIndex(level));
        world.add_component(entity, LodCrossfade(0.5));
        entity
    };
    let six = || loaded_mesh_handle(6);
    let leveled = spawn_leveled(&mut world, 1, vec![0], six(), &skinned_renderer);
    let unmapped = spawn_leveled(&mut world, 1, Vec::new(), six(), &skinned_renderer);
    let misnumbered = spawn_leveled(&mut world, 1, vec![0, 0], six(), &skinned_renderer);
    let past_base = spawn_leveled(&mut world, 1, vec![1], six(), &skinned_renderer);
    let pending = acacia_loader::Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    let unloaded = spawn_leveled(&mut world, 1, vec![0], pending, &skinned_renderer);
    let close = spawn_leveled(&mut world, 0, vec![0], six(), &skinned_renderer);
    let mut foreign_renderer = skinned_renderer.clone();
    foreign_renderer.set_skin_influences(
        acacia_core::SkinInfluences::new(
            vec![1; 2],
            vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }; 2],
        )
        .unwrap(),
    );
    let foreign_skin = spawn_leveled(&mut world, 1, vec![0], six(), &foreign_renderer);
    let foreign_skin_close = spawn_leveled(&mut world, 0, vec![0], six(), &foreign_renderer);
    let leveled_entities = [
        leveled,
        unmapped,
        misnumbered,
        past_base,
        unloaded,
        close,
        foreign_skin,
        foreign_skin_close,
    ];

    let mut visibility = VisibilityBitset3D::new();
    for entity in std::iter::once(skinned).chain(leveled_entities) {
        visibility.set(entity.index(), true);
    }

    install_instance_table(&mut world);
    sync_instance_table(&mut world);

    let mut shaders = acacia_shader::ShaderLibrary::new();
    let interface_digest = [1u8; 32];
    let mut backend_abi = Vec::new();
    backend_abi.extend_from_slice(b"WGPA");
    backend_abi.extend_from_slice(&acacia_rhi_wgpu::WGPU_SHADER_ABI_VERSION.to_le_bytes());
    backend_abi.extend_from_slice(&30u16.to_le_bytes());
    backend_abi.extend_from_slice(&[0u8; 2]);
    backend_abi.extend_from_slice(&interface_digest);
    backend_abi.extend_from_slice(&1u32.to_le_bytes());
    backend_abi.extend_from_slice(&1u64.to_le_bytes());
    backend_abi.extend_from_slice(&1u64.to_le_bytes());
    backend_abi.push(4);
    backend_abi.extend_from_slice(&[0u8; 3]);
    backend_abi.extend_from_slice(&7u32.to_le_bytes());
    backend_abi.extend_from_slice(b"cs_main");
    backend_abi.extend_from_slice(&0u32.to_le_bytes());
    backend_abi.extend_from_slice(&0u32.to_le_bytes());
    backend_abi.push(0);
    backend_abi.extend_from_slice(&[0u8; 3]);
    let entry_id = acacia_rhi::ShaderEntryPointId::new(1, 1).unwrap();
    let package = acacia_gpu::api::ShaderArtifactPackage::new(
        vec![acacia_rhi::ShaderDescriptor {
            label: Some("test_skinned_deform".to_string()),
            package_digest: [1u8; 32],
            artifact_digest: [1u8; 32],
            interface_digest,
            artifact: acacia_rhi::ShaderArtifact {
                backend: acacia_rhi::BackendId::WGPU,
                format: acacia_rhi::ArtifactFormatId::WGPU_WGSL,
                payload: b"@compute @workgroup_size(1) fn cs_main() {}".as_slice().into(),
                backend_abi: backend_abi.into(),
            },
        }],
        vec![acacia_gpu::api::ShaderEntryPoint {
            stage: acacia_rhi::ShaderStage::Compute,
            name: "cs_main".to_string(),
            id: entry_id,
        }],
        Vec::new(),
    )
    .unwrap();
    for kernel in ["skinned_deform", "skinned_surface_frame"] {
        shaders
            .insert(
                acacia_shader::VariantKey::new(kernel, std::collections::BTreeSet::new()),
                package.clone(),
            )
            .unwrap();
    }
    let mut skinned_store = acacia_render3d::SkinnedMeshGpuStore::new();
    skinned_store.install_deformer(acacia_render3d::SkinnedMeshDeformerGpu::from_library(&gpu, &shaders).unwrap());

    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(SamplerCache::new());
    world.insert_resource(MeshGpuStore::new());
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(defaults);
    world.insert_resource(materials);
    world.insert_resource(AuthoredMaterialGpuStore::new());
    world.insert_resource(AuthoredMaterialStore::new());
    world.insert_resource(visibility);
    world.insert_resource(DrawLists::new());
    world.insert_resource(crate::shadow_feature::ShadowCasters::default());
    world.insert_resource(BillboardQuadGpuMesh::new());
    world.insert_resource(acacia_render3d::StaticInstanceBatches::new());
    world.insert_resource(skinned_store);

    let mut init_sys = prepare_instance_table.into_system();
    init_sys.initialize(&mut world);
    init_sys.run(&mut world);

    let cam_data = make_camera();
    let job = CameraRenderJob {
        entity: camera,
        settings: camera_settings(&world, camera, &cam_data),
        camera: cam_data,
        transform: WorldTransform3D::identity(),
        zone_query: None,
        zone_anchor: None,
        is_main: true,
    };
    // `(index count, crossfade, vertex override)` of each leveled entity's
    // draw in `lists`, in `leveled_entities` order.
    let leveled_draws = |lists: &DrawLists| {
        leveled_entities.map(|entity| {
            lists
                .unlit
                .iter()
                .find(|cmd| cmd.entity_index == entity.index())
                .map(|cmd| {
                    (
                        cmd.gpu_mesh.index_count,
                        cmd.crossfade,
                        cmd.vertex_buffer_override.is_some(),
                    )
                })
        })
    };
    let expected = [
        Some((6, false, true)),
        Some((3, false, true)),
        Some((3, false, true)),
        Some((3, false, true)),
        Some((3, false, true)),
        Some((3, false, true)),
        None,
        None,
    ];
    // The level, without a crossfade; the base mesh for a level without
    // source vertices, a map of another length, a source past the base mesh,
    // a level still loading and at level 0; and nothing for a skin made for
    // another base mesh, at any level.
    assert!(camera_collection::collect_draw_lists_for_camera(&mut world, &job));
    {
        let lists = world.resource::<DrawLists>();
        assert!(
            lists
                .unlit
                .iter()
                .any(|cmd| cmd.entity_index == skinned.index() && cmd.vertex_buffer_override.is_some())
        );
        assert_eq!(leveled_draws(&lists), expected, "camera collection");
    }

    world.insert_resource(DrawLists::new());
    let mut frame_sys = collect_draw_lists.into_system();
    frame_sys.initialize(&mut world);
    frame_sys.run(&mut world);
    assert_eq!(
        leveled_draws(&world.resource::<DrawLists>()),
        expected,
        "frame collection"
    );
}
