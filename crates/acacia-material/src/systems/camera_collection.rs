use super::*;
use acacia_ecs::query::filter::QueryFilter;
use acacia_ecs::{Active, With, Without, World};

pub(super) type MeshRows = (
    With<WorldTransform3D>,
    With<MeshFilter>,
    With<MeshRenderer>,
    Without<SkinnedMeshRenderer>,
);
pub(super) type SkinnedMeshRows = (
    With<WorldTransform3D>,
    With<MeshFilter>,
    With<MeshRenderer>,
    With<SkinnedMeshRenderer>,
);
pub(super) type BillboardRows = (With<WorldTransform3D>, With<BillboardRenderer>);

/// The entities an `Active` query with filter `F` visits, in index order, so
/// the draws a frame prepares do not depend on archetype layout.
pub(super) fn active_entities<F: QueryFilter<Active>>(world: &World) -> Vec<Entity> {
    let mut entities = Vec::new();
    world.query_each::<Entity, Active, F>(|entity| entities.push(entity));
    entities.sort_unstable_by_key(|entity| entity.index());
    entities
}

pub(super) fn collect_draw_lists_for_camera(world: &mut acacia_ecs::World, job: &CameraRenderJob) -> bool {
    let gpu_cull_view = !camera_preparation::is_main_opaque_view(
        job.is_main,
        world.get_resource::<acacia_render3d::CaptureCamera3D>().is_some(),
    );
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<InstanceTable>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
        || world.get_resource::<MeshGpuStore>().is_none()
        || world.get_resource::<MaterialBindGroupStore>().is_none()
        || world.get_resource::<DefaultMaterialBindGroups>().is_none()
        || world.get_resource::<MaterialStore>().is_none()
        || world.get_resource::<AuthoredMaterialGpuStore>().is_none()
        || (!gpu_cull_view && world.get_resource::<VisibilityBitset3D>().is_none())
    {
        return false;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();
    let mut mesh_gpu_store = world.remove_resource::<MeshGpuStore>().unwrap();
    let mut table = world.remove_resource::<InstanceTable>().unwrap();
    let mut material_bind_groups = world.remove_resource::<MaterialBindGroupStore>().unwrap();
    let mut shader_variants = world.remove_resource::<ShaderVariantCache>();
    let mut shader_modules = world.remove_resource::<ShaderModuleStore>();
    let mut pipelines = world.remove_resource::<PipelineCache>();
    let target = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let graph_resources = match (shader_variants.as_mut(), shader_modules.as_mut(), pipelines.as_mut()) {
        (Some(variants), Some(modules), Some(pipelines)) => Some(GraphDrawPreparation {
            variants,
            modules,
            pipelines,
            target,
        }),
        _ => None,
    };
    let mut draw_lists = world.remove_resource::<DrawLists>().unwrap_or_default();
    let mut skinned_gpu_store = world.remove_resource::<SkinnedMeshGpuStore>();
    let mut billboard_quad = world.remove_resource::<BillboardQuadGpuMesh>().unwrap_or_default();
    let profiles = world.get_resource::<crate::DiffusionProfileTable>();
    draw_lists.clear();

    let mut live_materials = HashSet::new();
    let mut live_skinned_entities: HashSet<Entity> = HashSet::new();
    {
        let visibility = (!gpu_cull_view).then(|| world.resource::<VisibilityBitset3D>());
        let default_materials = world.resource::<DefaultMaterialBindGroups>();
        let material_store = world.resource::<MaterialStore>();
        let authored_materials = world.resource::<AuthoredMaterialGpuStore>();
        let object_materials = world.get_resource::<ObjectMaterialStore>();
        let vertex_overrides = world.get_resource::<MeshVertexOverrideStore>();
        let runtime_meshes = world.get_resource::<acacia_render3d::RuntimeMeshRegistry>();
        let frustum = (!gpu_cull_view).then(|| job.camera.frustum(&job.transform));
        let mut res = CollectionResources {
            gpu: &gpu,
            buffers: &mut buffers,
            uploads: &mut uploads,
            bind_groups: &mut bind_groups,
            textures: &mut textures,
            samplers: &mut samplers,
            mesh_gpu_store: &mut mesh_gpu_store,
            runtime_meshes: runtime_meshes.as_deref(),
            material_bind_groups: &mut material_bind_groups,
            default_materials: &default_materials,
            material_store: Some(&material_store),
            profiles: profiles.as_deref(),
            authored_materials: Some(&authored_materials),
            object_materials: object_materials.as_deref(),
            vertex_overrides: vertex_overrides.as_deref(),
            graph_resources,
            draw_lists: &mut draw_lists,
            live_materials: &mut live_materials,
        };

        for entity in active_entities::<MeshRows>(world) {
            let Some(transform) = world.get_component::<WorldTransform3D>(entity) else {
                continue;
            };
            let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
                continue;
            };
            let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
                continue;
            };
            if !acacia_core::engine::shadow_casting_mode_draws_in_scene(renderer.shadow_casting_mode()) {
                continue;
            }
            if let Some(vis) = visibility.as_deref()
                && !vis.test(entity.index())
            {
                continue;
            }
            let lod = MeshLod {
                level: world.get_component::<LodIndex>(entity).map(|l| l.0).unwrap_or(0),
                crossfade: world.get_component::<LodCrossfade>(entity).map_or(0.0, |c| c.0),
            };
            collect_mesh_entity(
                &mut res,
                &mut table,
                MeshCollectInput {
                    kind_label: "mesh",
                    entity,
                    transform: &transform,
                    mesh_filter: &mesh_filter,
                    renderer: &renderer,
                    crossfade: lod.crossfade != 0.0,
                    visible: true,
                    shadow_casters: None,
                },
                lod,
            );
        }

        if let Some(store) = skinned_gpu_store.as_mut() {
            for entity in active_entities::<SkinnedMeshRows>(world) {
                let Some(transform) = world.get_component::<WorldTransform3D>(entity) else {
                    continue;
                };
                let Some(mesh_filter) = world.get_component::<MeshFilter>(entity) else {
                    continue;
                };
                let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
                    continue;
                };
                let Some(skinned_renderer) = world.get_component::<SkinnedMeshRenderer>(entity) else {
                    continue;
                };
                if !acacia_core::engine::shadow_casting_mode_draws_in_scene(renderer.shadow_casting_mode()) {
                    continue;
                }
                if let Some(vis) = visibility.as_deref()
                    && !vis.test(entity.index())
                {
                    continue;
                }
                let lod_level = world.get_component::<LodIndex>(entity).map_or(0, |l| l.0);
                collect_skinned_entity(
                    &mut res,
                    &table,
                    store,
                    &mut live_skinned_entities,
                    &skinned_renderer,
                    MeshCollectInput {
                        kind_label: "skinned mesh",
                        entity,
                        transform: &transform,
                        mesh_filter: &mesh_filter,
                        renderer: &renderer,
                        crossfade: false,
                        visible: true,
                        shadow_casters: None,
                    },
                    lod_level,
                );
            }
            store.cleanup_stale(&live_skinned_entities, res.buffers);
        }

        for entity in active_entities::<BillboardRows>(world) {
            let Some(transform) = world.get_component::<WorldTransform3D>(entity) else {
                continue;
            };
            let Some(renderer) = world.get_component::<BillboardRenderer>(entity) else {
                continue;
            };
            if let Some(frustum) = frustum.as_ref() {
                let entity_layers = world
                    .get_component::<RenderLayers>(entity)
                    .map(|layers| *layers)
                    .unwrap_or_default();
                if !entity_layers.intersects(job.camera.culling_mask().value()) {
                    continue;
                }
                let radius = acacia_render3d::billboard_bounding_radius(renderer.size(), transform.scale());
                if !frustum.contains_sphere(transform.position(), radius) {
                    continue;
                }
            }
            collect_billboard_entity(&mut res, &table, &mut billboard_quad, entity, &transform, &renderer);
        }
        if let Some(batches) = world
            .get_resource::<acacia_render3d::StaticInstanceBatches>()
            .filter(|batches| !batches.is_empty())
        {
            let owners = active_entities::<()>(world)
                .into_iter()
                .filter(|entity| {
                    gpu_cull_view
                        || world
                            .get_component::<RenderLayers>(*entity)
                            .map(|layers| *layers)
                            .unwrap_or_default()
                            .intersects(job.camera.culling_mask().value())
                })
                .collect();
            let cull = match frustum.as_ref() {
                Some(frustum) => static_instance_draws::StaticCullMode::Frustum(Some(frustum)),
                None => static_instance_draws::StaticCullMode::Unculled,
            };
            collect_static_instance_draws(
                &batches,
                cull,
                &owners,
                res.draw_lists,
                StaticDrawResources {
                    gpu: res.gpu,
                    buffers: res.buffers,
                    bind_groups: res.bind_groups,
                    textures: res.textures,
                    samplers: res.samplers,
                    meshes: res.mesh_gpu_store,
                    runtime_meshes: res.runtime_meshes,
                    materials: res.material_bind_groups,
                    material_store: res.material_store,
                    profiles: res.profiles,
                    authored_materials: res.authored_materials,
                    defaults: res.default_materials,
                    shadows: None,
                },
                res.live_materials,
            );
        }
    }

    drop(profiles);
    let material_store = world.resource::<MaterialStore>();
    let authored_store = world.resource::<AuthoredMaterialStore>();
    let object_materials = world.get_resource::<ObjectMaterialStore>();
    material_bind_groups.cleanup_stale(
        &live_materials,
        crate::draw::TextureUsers {
            materials: Some(&*material_store),
            authored: Some(&*authored_store),
            objects: object_materials.as_deref(),
        },
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    drop(object_materials);
    drop(authored_store);
    drop(material_store);
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(uploads);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(samplers);
    world.insert_resource(mesh_gpu_store);
    world.insert_resource(table);
    world.insert_resource(material_bind_groups);
    world.insert_resource(draw_lists);
    world.insert_resource(billboard_quad);
    if let Some(variants) = shader_variants {
        world.insert_resource(variants);
    }
    if let Some(modules) = shader_modules {
        world.insert_resource(modules);
    }
    if let Some(cache) = pipelines {
        world.insert_resource(cache);
    }
    if let Some(store) = skinned_gpu_store {
        world.insert_resource(store);
    }
    true
}
