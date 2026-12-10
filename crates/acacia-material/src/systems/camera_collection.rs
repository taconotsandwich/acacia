use super::*;
use acacia_ecs::query::filter::QueryFilter;
use acacia_ecs::{Active, With, Without, World};

pub(super) type MeshRows = (
    With<GlobalTransform3D>,
    With<MeshFilter3D>,
    With<MeshRenderer3D>,
    Without<SkinnedMeshRenderer3D>,
);
pub(super) type SkinnedMeshRows = (
    With<GlobalTransform3D>,
    With<MeshFilter3D>,
    With<MeshRenderer3D>,
    With<SkinnedMeshRenderer3D>,
);
pub(super) type BillboardRows = (With<GlobalTransform3D>, With<BillboardRenderer>);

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
        || world.get_resource::<Tex2DRegistry>().is_none()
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
    let mut runtime_textures = world.remove_resource::<Tex2DRegistry>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();
    let mut mesh_gpu_store = world.remove_resource::<MeshGpuStore>().unwrap();
    let mut table = world.remove_resource::<InstanceTable>().unwrap();
    let mut material_bind_groups = world.remove_resource::<MaterialBindGroupStore>().unwrap();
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
        let vertex_overrides = world.get_resource::<MeshVertexOverrideStore>();
        let frustum = (!gpu_cull_view).then(|| job.camera.frustum(&job.transform));
        let mut res = CollectionResources {
            gpu: &gpu,
            buffers: &mut buffers,
            uploads: &mut uploads,
            bind_groups: &mut bind_groups,
            textures: &mut textures,
            runtime_textures: &mut runtime_textures,
            samplers: &mut samplers,
            mesh_gpu_store: &mut mesh_gpu_store,
            material_bind_groups: &mut material_bind_groups,
            default_materials: &default_materials,
            material_store: Some(&material_store),
            profiles: profiles.as_deref(),
            authored_materials: Some(&authored_materials),
            vertex_overrides: vertex_overrides.as_deref(),
            draw_lists: &mut draw_lists,
            live_materials: &mut live_materials,
        };

        for entity in active_entities::<MeshRows>(world) {
            let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            let Some(mesh_filter) = world.get_component::<MeshFilter3D>(entity) else {
                continue;
            };
            let Some(renderer) = world.get_component::<MeshRenderer3D>(entity) else {
                continue;
            };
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
                    camera_pos: Some(job.transform.position),
                    shadow_casters: None,
                },
                lod,
            );
        }

        if let Some(store) = skinned_gpu_store.as_mut() {
            for entity in active_entities::<SkinnedMeshRows>(world) {
                let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
                    continue;
                };
                let Some(mesh_filter) = world.get_component::<MeshFilter3D>(entity) else {
                    continue;
                };
                let Some(renderer) = world.get_component::<MeshRenderer3D>(entity) else {
                    continue;
                };
                let Some(skinned_renderer) = world.get_component::<SkinnedMeshRenderer3D>(entity) else {
                    continue;
                };
                if let Some(vis) = visibility.as_deref()
                    && !vis.test(entity.index())
                {
                    continue;
                }
                let crossfade = world.get_component::<LodCrossfade>(entity).is_some_and(|c| c.0 != 0.0);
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
                        crossfade,
                        visible: true,
                        camera_pos: Some(job.transform.position),
                        shadow_casters: None,
                    },
                );
            }
            store.cleanup_stale(&live_skinned_entities, res.buffers);
        }

        for entity in active_entities::<BillboardRows>(world) {
            let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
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
                if !entity_layers.intersects(job.camera.culling_mask) {
                    continue;
                }
                let size = sanitized_size(renderer.size);
                let radius = size.x.max(size.y) * transform.scale.length().max(1.0) * 0.5;
                if !frustum.contains_sphere(transform.position, radius) {
                    continue;
                }
            }
            let crossfade = world.get_component::<LodCrossfade>(entity).is_some_and(|c| c.0 != 0.0);
            let camera_distance = transform.position.distance(job.transform.position);
            collect_billboard_entity(
                &mut res,
                &mut table,
                &mut billboard_quad,
                entity,
                &transform,
                &renderer,
                &job.transform,
                camera_distance,
                crossfade,
            );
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
                            .intersects(job.camera.culling_mask)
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
                    runtime_textures: res.runtime_textures,
                    samplers: res.samplers,
                    meshes: res.mesh_gpu_store,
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
    material_bind_groups.cleanup_stale(
        &live_materials,
        Some(&*material_store),
        Some(&*authored_store),
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    drop(authored_store);
    drop(material_store);
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(uploads);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(runtime_textures);
    world.insert_resource(samplers);
    world.insert_resource(mesh_gpu_store);
    world.insert_resource(table);
    world.insert_resource(material_bind_groups);
    world.insert_resource(draw_lists);
    world.insert_resource(billboard_quad);
    if let Some(store) = skinned_gpu_store {
        world.insert_resource(store);
    }
    true
}
