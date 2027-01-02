use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::{Matrix4x4, Vector2};
mod fixtures;
use acacia_app::RenderLayerMask;
use acacia_ecs::World;
use acacia_render::camera::{CameraViewport, CameraViewportPixels};
use acacia_render::engine::RhiRenderGraph;
use acacia_render::pipeline::AcaciaRenderer;
use acacia_render3d::visibility::VisibilityBitset3D;
use acacia_render3d::{CameraLens, ProjectionType};
use fixtures::loaded_mesh_handle;
use glam::{Quat, Vec2, Vec3};

mod lod_crossfade;
mod skinned_bounds;
mod sort_keys;
mod static_instance_draws;

fn make_camera() -> Camera3D {
    Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(1.0)
        .unwrap()
        .with_lens(
            CameraLens::default()
                .with_field_of_view(std::f32::consts::FRAC_PI_2)
                .with_near_clip(0.1)
                .with_far_clip(100.0),
        )
        .unwrap()
}

#[test]
fn authored_draw_preparation_keeps_ordered_passes_in_each_render_phase() {
    let opaque: Arc<[acacia_gpu::GpuRenderPipelineId]> = Arc::from([
        acacia_gpu::GpuRenderPipelineId::PLACEHOLDER,
        acacia_gpu::GpuRenderPipelineId::PLACEHOLDER,
    ]);
    let transparent: Arc<[acacia_gpu::GpuRenderPipelineId]> = Arc::from([acacia_gpu::GpuRenderPipelineId::PLACEHOLDER]);
    let prepared = PreparedAuthoredDraw {
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        pipelines: AuthoredMaterialPipelines {
            opaque: opaque.clone(),
            transparent: transparent.clone(),
        },
        custom_tags: Arc::from([]),
    };
    let mut draw_lists = DrawLists::new();

    push_authored_draws(
        &mut draw_lists,
        prepared,
        AuthoredDrawSource {
            entity: Entity::new(17, 0),
            material_id: MaterialId(acacia_core::AssetId::NIL),
            gpu_mesh: GpuMesh {
                vertex_buffer: acacia_gpu::GpuBufferId::PLACEHOLDER,
                index_buffer: acacia_gpu::GpuBufferId::PLACEHOLDER,
                vertex_count: 3,
                index_count: 3,
                vertex_format: acacia_mesh::MeshVertexAttributes::Position,
                has_lightmap_uvs: false,
            },
            vertex_buffer_override: None,
            model_matrix: Mat4::IDENTITY,
            bounds_center: Vec3::ZERO,
            bounds_radius: 1.0,
            slot: 0,
            sort_layer: 2,
            sort_order: 3,
            crossfade: false,
            instances: None,
        },
    );

    assert_eq!(draw_lists.authored_opaque.len(), 1);
    assert_eq!(draw_lists.authored_transparent.len(), 1);
    assert!(Arc::ptr_eq(&draw_lists.authored_opaque[0].pipelines, &opaque));
    assert!(Arc::ptr_eq(&draw_lists.authored_transparent[0].pipelines, &transparent));
    assert_eq!(
        draw_lists.authored_transparent[0].sort_key,
        SortKey::encode(2, 3, 0, 17)
    );
}

#[test]
fn collect_draw_lists_clears_each_frame() {
    let mut draw_lists = DrawLists::new();
    draw_lists.clear();
    assert!(draw_lists.unlit.is_empty());
    assert!(draw_lists.lit.is_empty());
    assert!(draw_lists.gbuffer.is_empty());
}

#[test]
fn the_camera_3d_frame_draws_nothing_without_gpu() {
    let mut world = World::new();
    world.insert_resource(RhiRenderGraph::new(64, 64));
    world.insert_resource(AcaciaRenderer::new());
    register_camera_3d_frame(&mut world);

    acacia_render::render_pipeline_system(&mut world);

    let graph = world.resource::<RhiRenderGraph>();
    assert_eq!(graph.pass_count(), 0);
}

mod camera_outputs;

#[test]
fn visibility_filter_skips_invisible_entities() {
    let mut vis = VisibilityBitset3D::new();
    vis.set(0, true);
    vis.set(1, false);
    vis.set(2, true);

    assert!(vis.test(0));
    assert!(!vis.test(1));
    assert!(vis.test(2));
}

/// A loaded mesh handle whose `index_count` equals `index_count`, so the
/// resolved `GpuMesh` is identifiable by its index count.
#[cfg(test)]
/// The draw-build mesh resolution must return the GPU mesh for the selected
/// LOD level (distinct `index_count`): the primary mesh at LOD 0 and
/// `lod_meshes[L - 1]` at LOD `L`, falling back to the primary mesh when
/// `lod_meshes` is empty and when the selected LOD asset is not yet loaded. Runs on a real adapter so
/// the upload path (and resulting `index_count`) is exercised end to end.
#[test]
fn resolve_lod_gpu_mesh_swaps_to_selected_lod_with_fallbacks() {
    use acacia_core::AssetId;
    use acacia_gpu::BufferStore;
    use acacia_loader::Handle;
    use acacia_mesh::Mesh;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut store = MeshGpuStore::new();

    let multi_lod = acacia_render3d::engine::mesh_filter_with_lod_meshes(
        acacia_render3d::engine::mesh_filter_from_handle(loaded_mesh_handle(3)),
        vec![loaded_mesh_handle(30), loaded_mesh_handle(60), loaded_mesh_handle(90)],
    );

    // Forced LOD index picks the matching LOD mesh's index_count.
    let lod1 = resolve_lod_gpu_mesh(&multi_lod, 1, &mut store, &gpu, &mut buffers).expect("LOD 1 mesh resolves");
    assert_eq!(lod1.index_count, 30, "LOD 1 maps to lod_meshes[0]");
    let lod3 = resolve_lod_gpu_mesh(&multi_lod, 3, &mut store, &gpu, &mut buffers).expect("LOD 3 mesh resolves");
    assert_eq!(lod3.index_count, 90, "LOD 3 maps to lod_meshes[2]");

    // LOD 0 draws the primary mesh, the full-detail one.
    let lod0 = resolve_lod_gpu_mesh(&multi_lod, 0, &mut store, &gpu, &mut buffers).expect("LOD 0 mesh resolves");
    assert_eq!(lod0.index_count, 3, "LOD 0 maps to the primary mesh");

    // Out-of-range index falls back to the primary mesh.
    let oob = resolve_lod_gpu_mesh(&multi_lod, 7, &mut store, &gpu, &mut buffers)
        .expect("out-of-range LOD falls back to primary");
    assert_eq!(oob.index_count, 3, "out-of-range index uses primary mesh");

    // Common case: no LOD meshes authored -> primary mesh at any level.
    let no_lod = acacia_render3d::engine::mesh_filter_from_handle(loaded_mesh_handle(12));
    let primary =
        resolve_lod_gpu_mesh(&no_lod, 3, &mut store, &gpu, &mut buffers).expect("no-LOD entity resolves primary mesh");
    assert_eq!(primary.index_count, 12, "empty lod_meshes uses primary mesh");

    // Selected LOD asset not yet loaded -> primary mesh fallback (no pop).
    let loading: Handle<Mesh> = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&loading);
    let pending_lod = acacia_render3d::engine::mesh_filter_with_lod_meshes(
        acacia_render3d::engine::mesh_filter_from_handle(loaded_mesh_handle(7)),
        vec![loading],
    );
    let fallback = resolve_lod_gpu_mesh(&pending_lod, 1, &mut store, &gpu, &mut buffers)
        .expect("unloaded LOD mesh falls back to primary");
    assert_eq!(
        fallback.index_count, 7,
        "not-yet-loaded LOD mesh must fall back to the primary mesh"
    );
}

#[test]
fn camera_collection_skips_disabled_renderers() {
    use super::camera_collection::{BillboardRows, MeshRows, SkinnedMeshRows, active_entities};

    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    let mut spawn_mesh = |skinned: bool| {
        let entity = world.spawn();
        world.add_component(entity, WorldTransform3D::identity());
        world.add_component(
            entity,
            acacia_render3d::engine::mesh_filter_from_handle(loaded_mesh_handle(3)),
        );
        world.add_component(entity, MeshRenderer::default());
        if skinned {
            world.add_component(entity, SkinnedMeshRenderer::default());
        }
        entity
    };
    let mesh = spawn_mesh(false);
    let disabled_mesh = spawn_mesh(false);
    let skinned = spawn_mesh(true);
    let disabled_skin = spawn_mesh(true);
    let billboard = world.spawn();
    let disabled_billboard = world.spawn();
    for entity in [billboard, disabled_billboard] {
        world.add_component(entity, WorldTransform3D::identity());
        world.add_component(entity, BillboardRenderer::default());
    }
    world.set_component_enabled::<MeshRenderer>(disabled_mesh, false);
    world.set_component_enabled::<SkinnedMeshRenderer>(disabled_skin, false);
    world.set_component_enabled::<BillboardRenderer>(disabled_billboard, false);

    // A disabled skin leaves the mesh to draw unskinned.
    assert_eq!(active_entities::<MeshRows>(&world), vec![mesh, disabled_skin]);
    assert_eq!(active_entities::<SkinnedMeshRows>(&world), vec![skinned]);
    assert_eq!(active_entities::<BillboardRows>(&world), vec![billboard]);
}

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
        media_camera_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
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
            .with_material(mat_id.into())
            .with_size(Vector2::new(1.0, 1.0))
            .unwrap(),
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
        media_camera_layout: acacia_gpu::GpuBindGroupLayoutId::PLACEHOLDER,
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
    world.add_component(skinned, MeshRenderer::default().with_material(mat_id.into()));
    let mut skinned_renderer = SkinnedMeshRenderer::default();
    skinned_renderer.set_skinning(
        vec![Matrix4x4::IDENTITY],
        acacia_core::SkinInfluences::new(vec![1], vec![acacia_core::SkinInfluence::new(0, 1.0)]).unwrap(),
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
        world.add_component(entity, MeshRenderer::default().with_material(mat_id.into()));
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
        acacia_core::SkinInfluences::new(vec![1; 2], vec![acacia_core::SkinInfluence::new(0, 1.0); 2]).unwrap(),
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
