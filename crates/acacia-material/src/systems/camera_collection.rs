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

pub(super) fn collect_draw_lists_for_camera(
    world: &mut acacia_ecs::World,
    job: &CameraRenderJob,
) -> bool {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<InstanceGpuBuffer>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<Tex2DRegistry>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
        || world.get_resource::<MeshGpuStore>().is_none()
        || world.get_resource::<ModelBindGroupStore>().is_none()
        || world.get_resource::<MaterialBindGroupStore>().is_none()
        || world.get_resource::<UnlitPipelineRes>().is_none()
        || world.get_resource::<DefaultMaterialBindGroups>().is_none()
        || world.get_resource::<MaterialStore>().is_none()
        || world.get_resource::<AuthoredMaterialGpuStore>().is_none()
        || world.get_resource::<VisibilityBitset3D>().is_none()
    {
        return false;
    }

    let instances = world.resource::<InstanceGpuBuffer>().buffer;
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut runtime_textures = world.remove_resource::<Tex2DRegistry>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();
    let mut mesh_gpu_store = world.remove_resource::<MeshGpuStore>().unwrap();
    let mut model_bind_groups = world.remove_resource::<ModelBindGroupStore>().unwrap();
    let mut material_bind_groups = world.remove_resource::<MaterialBindGroupStore>().unwrap();
    let mut draw_lists = world.remove_resource::<DrawLists>().unwrap_or_default();
    let mut skinned_gpu_store = world.remove_resource::<SkinnedMeshGpuStore>();
    let mut billboard_quad = world
        .remove_resource::<BillboardQuadGpuMesh>()
        .unwrap_or_default();
    let mut instance_buffer = world.remove_resource::<InstanceBuffer>();
    let mut indirect_draws = world.remove_resource::<IndirectDrawBuffer>();
    let profiles = world.get_resource::<crate::DiffusionProfileTable>();
    draw_lists.clear();

    let mut live_entities: HashSet<Entity> = HashSet::new();
    let mut live_materials = HashSet::new();
    let mut live_skinned_entities: HashSet<Entity> = HashSet::new();
    {
        let visibility = world.resource::<VisibilityBitset3D>();
        let unlit_pipeline = world.resource::<UnlitPipelineRes>();
        let default_materials = world.resource::<DefaultMaterialBindGroups>();
        let material_store = world.resource::<MaterialStore>();
        let authored_materials = world.resource::<AuthoredMaterialGpuStore>();
        let vertex_overrides = world.get_resource::<MeshVertexOverrideStore>();
        let frustum = job.camera.frustum(&job.transform);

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
            if !visibility.test(entity.index()) {
                continue;
            }

            let Some(prepared) = prepare_material_draw(
                "mesh",
                entity,
                renderer.material,
                Some(&material_store),
                profiles.as_deref(),
                Some(&authored_materials),
                &mut material_bind_groups,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                &mut textures,
                &mut runtime_textures,
                &mut samplers,
                &default_materials,
            ) else {
                continue;
            };
            let is_transparent = matches!(
                &prepared,
                PreparedRendererMaterial::Builtin(prepared) if prepared.is_transparent
            );

            let lod_level = world
                .get_component::<LodIndex>(entity)
                .map(|l| l.0)
                .unwrap_or(0);
            let selected_mesh = mesh_filter.lod_mesh(lod_level);
            let bounds_mesh = selected_mesh.get().or_else(|| mesh_filter.mesh.get());
            let Some(bounds_mesh) = bounds_mesh else {
                continue;
            };
            let (bounds_center, bounds_radius) = bounding_sphere(&bounds_mesh.bounds, &transform);
            let Some(gpu_mesh) = resolve_lod_gpu_mesh(
                &mesh_filter,
                lod_level,
                &mut mesh_gpu_store,
                &gpu,
                &mut buffers,
            ) else {
                continue;
            };
            let model_matrix = Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation,
                transform.position,
            );
            let model_bind_group = model_bind_groups.get_or_update(
                entity,
                ModelBindGroupUpdateResources {
                    gpu: &gpu,
                    buffers: &mut buffers,
                    uploads: &mut uploads,
                    bind_groups: &mut bind_groups,
                    instances,
                },
                unlit_pipeline.model_bg_layout,
                &model_matrix,
            );
            let moving = model_bind_groups.is_moving(entity);
            let vertex_buffer_override = vertex_overrides
                .as_deref()
                .and_then(|overrides| overrides.get(entity));
            live_entities.insert(entity);
            live_materials.insert(renderer.material);

            let crossfade = world
                .get_component::<LodCrossfade>(entity)
                .map(|c| c.0 != 0.0)
                .unwrap_or(false);
            let camera_distance = transform.position.distance(job.transform.position);
            let sort_key = if is_transparent {
                SortKey::encode_transparent(
                    renderer.sort_layer,
                    renderer.sort_order,
                    camera_distance,
                    entity.index(),
                )
            } else {
                SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
            };
            match prepared {
                PreparedRendererMaterial::Builtin(prepared) => {
                    let command = DrawCommand {
                        entity_index: entity.index(),
                        material_id: renderer.material,
                        gpu_mesh,
                        vertex_buffer_override,
                        model_matrix,
                        bounds_center,
                        bounds_radius,
                        material_bind_groups: prepared.material_bind_groups,
                        model_bind_group,
                        previous_vertex_buffer: None,
                        moving,
                        alpha_mode: prepared.alpha_mode,
                        pipeline_kind: prepared.pipeline_kind,
                        material_passes: prepared.material_passes,
                        casts_shadows: renderer.casts_shadows,
                        indirect_args_offset: None,
                        sort_key,
                        crossfade,
                        double_sided: prepared.double_sided,
                        instances: None,
                    };
                    push_draw_command(&mut draw_lists, command, prepared.list);
                }
                PreparedRendererMaterial::Authored(prepared) => {
                    push_authored_draws(
                        &mut draw_lists,
                        prepared,
                        AuthoredDrawSource {
                            entity_index: entity.index(),
                            material_id: renderer.material,
                            gpu_mesh,
                            vertex_buffer_override,
                            model_matrix,
                            bounds_center,
                            bounds_radius,
                            model_bind_group,
                            sort_layer: renderer.sort_layer,
                            sort_order: renderer.sort_order,
                            camera_distance,
                            crossfade,
                        },
                    );
                }
            }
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
                let Some(skinned_renderer) = world.get_component::<SkinnedMeshRenderer3D>(entity)
                else {
                    continue;
                };
                if !visibility.test(entity.index()) {
                    continue;
                }

                let Some(prepared) = prepare_material_draw(
                    "skinned mesh",
                    entity,
                    renderer.material,
                    Some(&material_store),
                    profiles.as_deref(),
                    Some(&authored_materials),
                    &mut material_bind_groups,
                    &gpu,
                    &mut buffers,
                    &mut bind_groups,
                    &mut textures,
                    &mut runtime_textures,
                    &mut samplers,
                    &default_materials,
                ) else {
                    continue;
                };
                let is_transparent = matches!(
                    &prepared,
                    PreparedRendererMaterial::Builtin(prepared) if prepared.is_transparent
                );

                let Some(mesh) = mesh_filter.mesh.get() else {
                    continue;
                };
                let (bounds_center, bounds_radius) = bounding_sphere(&mesh.bounds, &transform);
                let Some(gpu_mesh) = mesh_gpu_store
                    .get_or_upload(&mesh_filter.mesh, &gpu, &mut buffers)
                    .cloned()
                else {
                    continue;
                };
                let skinned_vertex_buffer = if let Some(prepared) =
                    store.get_current(entity, &mesh, skinned_renderer.geometry_revision())
                {
                    prepared
                } else {
                    let Some(prepared) = store.prepare(
                        entity,
                        Arc::clone(&mesh),
                        &skinned_renderer,
                        gpu_mesh.vertex_buffer,
                        &gpu,
                        &mut buffers,
                        &mut uploads,
                    ) else {
                        continue;
                    };
                    prepared
                };
                live_skinned_entities.insert(entity);
                let model_matrix = Mat4::from_scale_rotation_translation(
                    transform.scale,
                    transform.rotation,
                    transform.position,
                );
                let model_bind_group = model_bind_groups.get_or_update(
                    entity,
                    ModelBindGroupUpdateResources {
                        gpu: &gpu,
                        buffers: &mut buffers,
                        uploads: &mut uploads,
                        bind_groups: &mut bind_groups,
                        instances,
                    },
                    unlit_pipeline.model_bg_layout,
                    &model_matrix,
                );
                let previous_vertex_buffer = store.previous_vertices(entity);
                let moving =
                    model_bind_groups.is_moving(entity) || previous_vertex_buffer.is_some();
                live_entities.insert(entity);
                live_materials.insert(renderer.material);

                let crossfade = world
                    .get_component::<LodCrossfade>(entity)
                    .map(|c| c.0 != 0.0)
                    .unwrap_or(false);
                let camera_distance = transform.position.distance(job.transform.position);
                let sort_key = if is_transparent {
                    SortKey::encode_transparent(
                        renderer.sort_layer,
                        renderer.sort_order,
                        camera_distance,
                        entity.index(),
                    )
                } else {
                    SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
                };
                match prepared {
                    PreparedRendererMaterial::Builtin(prepared) => {
                        let command = DrawCommand {
                            entity_index: entity.index(),
                            material_id: renderer.material,
                            gpu_mesh,
                            vertex_buffer_override: Some(skinned_vertex_buffer),
                            model_matrix,
                            bounds_center,
                            bounds_radius,
                            material_bind_groups: prepared.material_bind_groups,
                            model_bind_group,
                            previous_vertex_buffer,
                            moving,
                            alpha_mode: prepared.alpha_mode,
                            pipeline_kind: prepared.pipeline_kind,
                            material_passes: prepared.material_passes,
                            casts_shadows: renderer.casts_shadows,
                            indirect_args_offset: None,
                            sort_key,
                            crossfade,
                            double_sided: prepared.double_sided,
                            instances: None,
                        };
                        push_draw_command(&mut draw_lists, command, prepared.list);
                    }
                    PreparedRendererMaterial::Authored(prepared) => {
                        push_authored_draws(
                            &mut draw_lists,
                            prepared,
                            AuthoredDrawSource {
                                entity_index: entity.index(),
                                material_id: renderer.material,
                                gpu_mesh,
                                vertex_buffer_override: Some(skinned_vertex_buffer),
                                model_matrix,
                                bounds_center,
                                bounds_radius,
                                model_bind_group,
                                sort_layer: renderer.sort_layer,
                                sort_order: renderer.sort_order,
                                camera_distance,
                                crossfade,
                            },
                        );
                    }
                }
            }
            store.cleanup_stale(&live_skinned_entities, &mut buffers);
        }

        for entity in active_entities::<BillboardRows>(world) {
            let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            let Some(renderer) = world.get_component::<BillboardRenderer>(entity) else {
                continue;
            };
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

            let Some(prepared) = prepare_material_draw(
                "billboard",
                entity,
                renderer.material,
                Some(&material_store),
                profiles.as_deref(),
                Some(&authored_materials),
                &mut material_bind_groups,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                &mut textures,
                &mut runtime_textures,
                &mut samplers,
                &default_materials,
            ) else {
                continue;
            };
            let Some(gpu_mesh) = billboard_quad.get_or_upload(&gpu, &mut buffers).cloned() else {
                continue;
            };
            let model_matrix = billboard_model_matrix(
                transform.position,
                renderer.size,
                transform.scale,
                &job.transform,
            );
            let model_bind_group = model_bind_groups.get_or_update(
                entity,
                ModelBindGroupUpdateResources {
                    gpu: &gpu,
                    buffers: &mut buffers,
                    uploads: &mut uploads,
                    bind_groups: &mut bind_groups,
                    instances,
                },
                unlit_pipeline.model_bg_layout,
                &model_matrix,
            );
            let moving = model_bind_groups.is_moving(entity);
            live_entities.insert(entity);
            live_materials.insert(renderer.material);

            let crossfade = world
                .get_component::<LodCrossfade>(entity)
                .map(|c| c.0 != 0.0)
                .unwrap_or(false);
            let camera_distance = transform.position.distance(job.transform.position);
            let sort_key = if matches!(
                &prepared,
                PreparedRendererMaterial::Builtin(prepared) if prepared.is_transparent
            ) {
                SortKey::encode_transparent(
                    renderer.sort_layer,
                    renderer.sort_order,
                    camera_distance,
                    entity.index(),
                )
            } else {
                SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
            };
            match prepared {
                PreparedRendererMaterial::Builtin(prepared) => {
                    let command = DrawCommand {
                        entity_index: entity.index(),
                        material_id: renderer.material,
                        gpu_mesh,
                        vertex_buffer_override: None,
                        model_matrix,
                        bounds_center: transform.position,
                        bounds_radius: radius,
                        material_bind_groups: prepared.material_bind_groups,
                        model_bind_group,
                        previous_vertex_buffer: None,
                        moving,
                        alpha_mode: prepared.alpha_mode,
                        pipeline_kind: prepared.pipeline_kind,
                        material_passes: prepared.material_passes,
                        casts_shadows: false,
                        indirect_args_offset: None,
                        sort_key,
                        crossfade,
                        double_sided: prepared.double_sided,
                        instances: None,
                    };
                    push_draw_command(&mut draw_lists, command, prepared.list);
                }
                PreparedRendererMaterial::Authored(prepared) => {
                    push_authored_draws(
                        &mut draw_lists,
                        prepared,
                        AuthoredDrawSource {
                            entity_index: entity.index(),
                            material_id: renderer.material,
                            gpu_mesh,
                            vertex_buffer_override: None,
                            model_matrix,
                            bounds_center: transform.position,
                            bounds_radius: radius,
                            model_bind_group,
                            sort_layer: renderer.sort_layer,
                            sort_order: renderer.sort_order,
                            camera_distance,
                            crossfade,
                        },
                    );
                }
            }
        }
        if let Some(batches) = world
            .get_resource::<acacia_render3d::StaticInstanceBatches>()
            .filter(|batches| !batches.is_empty())
        {
            let owners = active_entities::<()>(world)
                .into_iter()
                .filter(|entity| {
                    world
                        .get_component::<RenderLayers>(*entity)
                        .map(|layers| *layers)
                        .unwrap_or_default()
                        .intersects(job.camera.culling_mask)
                })
                .collect();
            collect_static_instance_draws(
                &batches,
                Some(&frustum),
                &owners,
                &mut draw_lists,
                StaticDrawResources {
                    gpu: &gpu,
                    buffers: &mut buffers,
                    bind_groups: &mut bind_groups,
                    textures: &mut textures,
                    runtime_textures: &mut runtime_textures,
                    samplers: &mut samplers,
                    meshes: &mut mesh_gpu_store,
                    materials: &mut material_bind_groups,
                    material_store: Some(&material_store),
                    profiles: profiles.as_deref(),
                    authored_materials: Some(&authored_materials),
                    defaults: &default_materials,
                    shadows: None,
                },
                &mut live_materials,
            );
        }
    }

    drop(profiles);
    model_bind_groups.cleanup_stale(&live_entities, &mut buffers, &mut bind_groups);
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
    draw_lists.sort();
    if let Some(instances) = instance_buffer.as_mut() {
        draw_lists.rebuild_instance_buffer(instances);
        model_bind_groups.update_instance_history(instances);
        // Reconcile the hash `material_id` packed by `rebuild_instance_buffer`
        // with the dense bindless slots the GPU-driven unlit fragment indexes,
        // for the draws routed through that path this frame (no-op otherwise).
        if let Some(slots) = world.get_resource::<crate::gpu_driven_unlit::BindlessInstanceSlots>()
        {
            instances.remap_material_ids(&slots.0);
        }
    }
    if let Some(indirect) = indirect_draws.as_mut() {
        if gpu.supports_multi_draw_indirect() {
            draw_lists.rebuild_indirect_draws(indirect);
            let _ = indirect.upload(&gpu, &mut buffers, &mut uploads);
        }
    }

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(uploads);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(runtime_textures);
    world.insert_resource(samplers);
    world.insert_resource(mesh_gpu_store);
    world.insert_resource(model_bind_groups);
    world.insert_resource(material_bind_groups);
    world.insert_resource(draw_lists);
    world.insert_resource(billboard_quad);
    if let Some(instances) = instance_buffer {
        world.insert_resource(instances);
    }
    if let Some(store) = skinned_gpu_store {
        world.insert_resource(store);
    }
    if let Some(indirect) = indirect_draws {
        world.insert_resource(indirect);
    }
    true
}
