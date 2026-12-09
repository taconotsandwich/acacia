use super::*;

/// Runs in PreRender. Selects the highest-priority enabled camera an
/// [`ExclusiveCamera3D`] admits and uploads its view/projection matrices and
/// the exposure it resolves to this frame to the GPU uniform buffer.
pub fn prepare_camera_uniforms(world: &mut acacia_ecs::World) {
    let exclusive = ExclusiveCamera3D::of(world);
    let mut chosen: Option<(i32, Entity)> = None;
    world.query_each::<(Entity, &Camera3D, &GlobalTransform3D), Active, ()>(|(entity, camera, _)| {
        // The last of the cameras that share the highest priority wins.
        if ExclusiveCamera3D::admits(exclusive.as_ref(), entity)
            && chosen.is_none_or(|(priority, _)| camera.priority >= priority)
        {
            chosen = Some((camera.priority, entity));
        }
    });
    let Some((_, entity)) = chosen else {
        return;
    };

    let uniforms = {
        let (Some(camera), Some(transform)) = (
            world.get_component::<Camera3D>(entity),
            world.get_component::<GlobalTransform3D>(entity),
        ) else {
            return;
        };
        let pre_exposure = acacia_render3d::camera3d_exposure(world, entity, &camera).pre_exposure;
        let view = acacia_render3d::current_render_view_from_camera3d(entity, &camera, &transform);
        camera_uniforms(&camera, &transform, pre_exposure, &view, 0)
    };
    queue_camera_uniforms(world, &uniforms);
}

/// Runs in PreRender after frustum culling. Collects frame-wide shadow
/// geometry and keeps the camera draw lists restricted to visible entities.
///
/// Routes known material types to their draw lists. Entities without a loaded
/// mesh, GPU mesh, or known material are skipped.
#[allow(clippy::type_complexity)]
pub fn collect_draw_lists(
    renderables: Query<
        '_,
        (
            Entity,
            &GlobalTransform3D,
            &MeshFilter3D,
            &MeshRenderer3D,
            Option<&SkinnedMeshRenderer3D>,
            Option<&LodCrossfade>,
            Option<&LodIndex>,
        ),
        Active,
    >,
    skinned_renderables: Query<
        '_,
        (
            Entity,
            &GlobalTransform3D,
            &MeshFilter3D,
            &MeshRenderer3D,
            &SkinnedMeshRenderer3D,
            Option<&LodCrossfade>,
        ),
        Active,
    >,
    visibility: Res<VisibilityBitset3D>,
    view_resources: (
        Query<'_, (Entity, &Camera3D, &GlobalTransform3D), Active>,
        Query<'_, (Entity, Option<&RenderLayers>), Active>,
        Option<Res<'_, ExclusiveCamera3D>>,
    ),
    draw_resources: (ResMut<DrawLists>, ResMut<crate::shadow_feature::ShadowCasters>),
    gpu_resources: CollectDrawGpuResources<'_>,
    scene_resources: CollectDrawSceneResources<'_>,
) {
    let (cameras, owners, exclusive) = view_resources;
    let (mut draw_lists, mut shadow_casters) = draw_resources;
    draw_lists.clear();
    shadow_casters.clear();
    let (
        gpu,
        buffers,
        uploads,
        bind_groups,
        textures,
        runtime_textures,
        samplers,
        mesh_gpu_store,
        model_bind_groups,
        material_bind_groups,
        default_materials,
        instance_gpu_buffer,
    ) = gpu_resources;
    let (
        material_store,
        profiles,
        authored_materials,
        authored_assets,
        vertex_overrides,
        skinned_gpu_store,
        instance_buffer,
        indirect_draws,
        static_batches,
        mut motion_resets,
    ) = scene_resources;
    let (
        Some(gpu),
        Some(mut buffers),
        Some(mut uploads),
        Some(mut bind_groups),
        Some(mut textures),
        Some(mut runtime_textures),
        Some(mut samplers),
        Some(mut mesh_gpu_store),
        Some(mut model_bind_groups),
        Some(mut material_bind_groups),
        Some(default_materials),
        Some(instance_gpu_buffer),
    ) = (
        gpu,
        buffers,
        uploads,
        bind_groups,
        textures,
        runtime_textures,
        samplers,
        mesh_gpu_store,
        model_bind_groups,
        material_bind_groups,
        default_materials,
        instance_gpu_buffer,
    )
    else {
        return;
    };
    // The first history consumer seals the shared request snapshot. Earlier
    // PreRender writes are included; later outputs reuse it unchanged.
    if let Some(resets) = motion_resets.as_deref_mut() {
        resets.seal();
    }
    // Once a frame, before any draw of the frame updates a model matrix.
    model_bind_groups.begin_frame();
    if let Some(resets) = motion_resets {
        for (entity, destination) in resets.iter() {
            model_bind_groups.reset_previous_model_matrix(entity, destination);
        }
    }
    material_bind_groups.begin_frame();
    let instances = instance_gpu_buffer.buffer;
    let mut live_entities: HashSet<Entity> = HashSet::new();
    let mut live_materials = HashSet::new();
    let mut live_skinned_entities: HashSet<Entity> = HashSet::new();
    let mut res = CollectionResources {
        gpu: &gpu,
        buffers: &mut buffers,
        uploads: &mut uploads,
        bind_groups: &mut bind_groups,
        textures: &mut textures,
        runtime_textures: &mut runtime_textures,
        samplers: &mut samplers,
        mesh_gpu_store: &mut mesh_gpu_store,
        model_bind_groups: &mut model_bind_groups,
        material_bind_groups: &mut material_bind_groups,
        default_materials: &default_materials,
        material_store: material_store.as_deref(),
        profiles: profiles.as_deref(),
        authored_materials: authored_materials.as_deref(),
        vertex_overrides: vertex_overrides.as_deref(),
        instances,
        model_bg_layout: default_materials.model_layout,
        draw_lists: &mut draw_lists,
        live_entities: &mut live_entities,
        live_materials: &mut live_materials,
    };

    for (entity, transform, mesh_filter, renderer, skinned_renderer, crossfade, lod_index) in renderables.iter() {
        if skinned_renderer.is_some() {
            continue;
        }
        let visible = visibility.test(entity.index());
        if !visible && !renderer.casts_shadows {
            continue;
        }
        collect_mesh_entity(
            &mut res,
            MeshCollectInput {
                kind_label: "mesh",
                entity,
                transform,
                mesh_filter,
                renderer,
                crossfade: crossfade.is_some_and(|value| value.0 != 0.0),
                visible,
                camera_pos: None,
                shadow_casters: Some(&mut shadow_casters),
            },
            MeshLod {
                level: lod_index.map(|l| l.0).unwrap_or(0),
                crossfade: crossfade.map_or(0.0, |value| value.0),
            },
        );
    }
    if let Some(mut skinned_gpu_store) = skinned_gpu_store {
        skinned_gpu_store.begin_frame();
        for (entity, transform, mesh_filter, renderer, skinned_renderer, crossfade) in skinned_renderables.iter() {
            let visible = visibility.test(entity.index());
            if !visible && !renderer.casts_shadows {
                continue;
            }
            collect_skinned_entity(
                &mut res,
                &mut skinned_gpu_store,
                &mut live_skinned_entities,
                skinned_renderer,
                MeshCollectInput {
                    kind_label: "skinned mesh",
                    entity,
                    transform,
                    mesh_filter,
                    renderer,
                    crossfade: crossfade.is_some_and(|value| value.0 != 0.0),
                    visible,
                    camera_pos: None,
                    shadow_casters: Some(&mut shadow_casters),
                },
            );
        }
        skinned_gpu_store.cleanup_stale(&live_skinned_entities, res.buffers);
    }
    if let Some(batches) = static_batches.filter(|batches| !batches.is_empty()) {
        let camera = cameras
            .iter()
            .filter(|(entity, _, _)| ExclusiveCamera3D::admits(exclusive.as_deref(), *entity))
            .max_by_key(|(_, camera, _)| camera.priority);
        let frustum = camera.as_ref().map(|(_, camera, transform)| camera.frustum(transform));
        let shadow_owners = owners.iter().map(|(entity, _)| entity).collect();
        let owners = owners
            .iter()
            .filter_map(|(entity, layers)| {
                camera
                    .as_ref()
                    .is_none_or(|(_, camera, _)| layers.copied().unwrap_or_default().intersects(camera.culling_mask))
                    .then_some(entity)
            })
            .collect();
        collect_static_instance_draws(
            &batches,
            frustum.as_ref(),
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
                material_store: material_store.as_deref(),
                profiles: profiles.as_deref(),
                authored_materials: authored_materials.as_deref(),
                defaults: &default_materials,
                shadows: Some(static_instance_draws::ShadowCollection {
                    owners: &shadow_owners,
                    casters: &mut shadow_casters,
                }),
            },
            &mut live_materials,
        );
    }
    model_bind_groups.cleanup_stale(&live_entities, &mut buffers, &mut bind_groups);
    material_bind_groups.cleanup_stale(
        &live_materials,
        material_store.as_deref(),
        authored_assets.as_deref(),
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    draw_lists.sort();
    if let Some(mut instance_buffer) = instance_buffer {
        draw_lists.rebuild_instance_buffer(&mut instance_buffer);
        model_bind_groups.update_instance_history(&mut instance_buffer);
    }
    // The indirect args buffer is allocated with INDIRECT usage, which requires
    // the INDIRECT_EXECUTION downlevel flag. On devices that lack it (e.g. the
    // iOS Simulator) skip building it; the draw features fall back to direct
    // draws under the same capability check.
    if let Some(mut indirect_draws) = indirect_draws
        && gpu.supports_multi_draw_indirect()
        && acacia_render3d::supports_indirect_first_instance(&gpu)
    {
        draw_lists.rebuild_indirect_draws(&mut indirect_draws);
        let _ = indirect_draws.upload(&gpu, &mut buffers, &mut uploads);
    }
}
