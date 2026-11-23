use super::*;

/// Runs in PreRender. Selects the highest-priority enabled camera an
/// [`ExclusiveCamera3D`] admits and uploads its view/projection matrices and
/// the exposure it resolves to this frame to the GPU uniform buffer.
pub fn prepare_camera_uniforms(world: &mut acacia_ecs::World) {
    let exclusive = ExclusiveCamera3D::of(world);
    let mut chosen: Option<(i32, Entity)> = None;
    world.query_each::<(Entity, &Camera3D, &WorldTransform3D), Active, ()>(|(entity, camera, _)| {
        // The last of the cameras that share the highest priority wins.
        if ExclusiveCamera3D::admits(exclusive.as_ref(), entity)
            && acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready()
            && chosen.is_none_or(|(priority, _)| camera.priority() >= priority)
        {
            chosen = Some((camera.priority(), entity));
        }
    });
    let Some((_, entity)) = chosen else {
        return;
    };

    let uniforms = {
        let (Some(camera), Some(transform)) = (
            world.get_component::<Camera3D>(entity),
            world.get_component::<WorldTransform3D>(entity),
        ) else {
            return;
        };
        let pre_exposure = acacia_render3d::camera_3d_exposure(world, entity, &camera).pre_exposure;
        let target =
            acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).handle_bits();
        let view = acacia_render3d::current_render_view_from_camera_3d(entity, &camera, &transform, target);
        camera_uniforms(&camera, &transform, pre_exposure, &view, 0)
    };
    queue_camera_uniforms(world, &uniforms);
}

pub(crate) fn resolved_entity_lod(lod_index: Option<&LodIndex>, table: &InstanceTable, entity: Entity) -> u8 {
    if let Some(slot) = table.slot_of(entity) {
        return table.record(slot).lod_level.min(u8::MAX as u32) as u8;
    }
    lod_index.map_or(0, |l| l.0)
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
            &WorldTransform3D,
            &MeshFilter,
            &MeshRenderer,
            Option<&SkinnedMeshRenderer>,
            Option<&LodCrossfade>,
            Option<&LodIndex>,
        ),
        Active,
    >,
    skinned_renderables: Query<
        '_,
        (
            Entity,
            &WorldTransform3D,
            &MeshFilter,
            &MeshRenderer,
            &SkinnedMeshRenderer,
            Option<&LodIndex>,
        ),
        Active,
    >,
    visibility: Res<VisibilityBitset3D>,
    view_resources: (
        Query<'_, (Entity, &Camera3D, &WorldTransform3D), Active>,
        Query<'_, (Entity, Option<&RenderLayers>), Active>,
        Option<Res<'_, ExclusiveCamera3D>>,
    ),
    draw_resources: (
        ResMut<DrawLists>,
        ResMut<crate::shadow_feature::ShadowCasters>,
        CollectShaderGraphGpuResources<'_>,
    ),
    gpu_resources: CollectDrawGpuResources<'_>,
    scene_resources: CollectDrawSceneResources<'_>,
) {
    let (cameras, owners, exclusive) = view_resources;
    let (mut draw_lists, mut shadow_casters, graph_gpu_resources) = draw_resources;
    draw_lists.clear();
    shadow_casters.clear();
    let (
        gpu,
        buffers,
        uploads,
        bind_groups,
        textures,
        samplers,
        mesh_gpu_store,
        instance_table,
        material_bind_groups,
        default_materials,
    ) = gpu_resources;
    let (mut shader_variants, mut shader_modules, mut pipelines, target_settings) = graph_gpu_resources;
    let (
        material_store,
        profiles,
        authored_materials,
        authored_assets,
        object_materials,
        vertex_overrides,
        skinned_gpu_store,
        static_batches,
        runtime_meshes,
    ) = scene_resources;
    let (
        Some(gpu),
        Some(mut buffers),
        Some(mut uploads),
        Some(mut bind_groups),
        Some(mut textures),
        Some(mut samplers),
        Some(mut mesh_gpu_store),
        Some(mut table),
        Some(mut material_bind_groups),
        Some(default_materials),
    ) = (
        gpu,
        buffers,
        uploads,
        bind_groups,
        textures,
        samplers,
        mesh_gpu_store,
        instance_table,
        material_bind_groups,
        default_materials,
    )
    else {
        return;
    };
    material_bind_groups.begin_frame();
    let graph_resources = match (
        shader_variants.as_deref_mut(),
        shader_modules.as_deref_mut(),
        pipelines.as_deref_mut(),
        target_settings.as_deref().copied(),
    ) {
        (Some(variants), Some(modules), Some(pipelines), Some(target)) => Some(GraphDrawPreparation {
            variants,
            modules,
            pipelines,
            target,
        }),
        _ => None,
    };
    let mut live_materials = HashSet::new();
    let mut live_skinned_entities: HashSet<Entity> = HashSet::new();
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
        material_store: material_store.as_deref(),
        profiles: profiles.as_deref(),
        authored_materials: authored_materials.as_deref(),
        object_materials: object_materials.as_deref(),
        vertex_overrides: vertex_overrides.as_deref(),
        graph_resources,
        draw_lists: &mut draw_lists,
        live_materials: &mut live_materials,
    };

    for (entity, transform, mesh_filter, renderer, skinned_renderer, crossfade, lod_index) in renderables.iter() {
        if skinned_renderer.is_some() {
            continue;
        }
        let mode = renderer.shadow_casting_mode();
        let draws_in_scene = acacia_core::engine::shadow_casting_mode_draws_in_scene(mode);
        let casts_shadows = acacia_core::engine::shadow_casting_mode_casts_shadows(mode);
        let visible = draws_in_scene && visibility.test(entity.index());
        if !visible && !casts_shadows {
            continue;
        }
        let lod_level = resolved_entity_lod(lod_index, &table, entity);
        collect_mesh_entity(
            &mut res,
            &mut table,
            MeshCollectInput {
                kind_label: "mesh",
                entity,
                transform,
                mesh_filter,
                renderer,
                crossfade: crossfade.is_some_and(|value| value.0 != 0.0),
                visible,
                shadow_casters: Some(&mut shadow_casters),
            },
            MeshLod {
                level: lod_level,
                crossfade: crossfade.map_or(0.0, |value| value.0),
            },
        );
    }
    if let Some(mut skinned_gpu_store) = skinned_gpu_store {
        skinned_gpu_store.begin_frame();
        for (entity, transform, mesh_filter, renderer, skinned_renderer, lod_index) in skinned_renderables.iter() {
            let mode = renderer.shadow_casting_mode();
            let draws_in_scene = acacia_core::engine::shadow_casting_mode_draws_in_scene(mode);
            let casts_shadows = acacia_core::engine::shadow_casting_mode_casts_shadows(mode);
            let visible = draws_in_scene && visibility.test(entity.index());
            if !visible && !casts_shadows {
                continue;
            }
            let lod_level = resolved_entity_lod(lod_index, &table, entity);
            collect_skinned_entity(
                &mut res,
                &table,
                &mut skinned_gpu_store,
                &mut live_skinned_entities,
                skinned_renderer,
                MeshCollectInput {
                    kind_label: "skinned mesh",
                    entity,
                    transform,
                    mesh_filter,
                    renderer,
                    crossfade: false,
                    visible,
                    shadow_casters: Some(&mut shadow_casters),
                },
                lod_level,
            );
        }
        skinned_gpu_store.cleanup_stale(&live_skinned_entities, res.buffers);
    }
    if let Some(batches) = static_batches.filter(|batches| !batches.is_empty()) {
        let camera = cameras
            .iter()
            .filter(|(entity, _, _)| ExclusiveCamera3D::admits(exclusive.as_deref(), *entity))
            .max_by_key(|(_, camera, _)| camera.priority());
        let frustum = camera.as_ref().map(|(_, camera, transform)| camera.frustum(transform));
        let shadow_owners = owners.iter().map(|(entity, _)| entity).collect();
        let owners = owners
            .iter()
            .filter_map(|(entity, layers)| {
                camera
                    .as_ref()
                    .is_none_or(|(_, camera, _)| {
                        layers
                            .copied()
                            .unwrap_or_default()
                            .intersects(camera.culling_mask().value())
                    })
                    .then_some(entity)
            })
            .collect();
        collect_static_instance_draws(
            &batches,
            static_instance_draws::StaticCullMode::Frustum(frustum.as_ref()),
            &owners,
            &mut draw_lists,
            StaticDrawResources {
                gpu: &gpu,
                buffers: &mut buffers,
                bind_groups: &mut bind_groups,
                textures: &mut textures,
                samplers: &mut samplers,
                meshes: &mut mesh_gpu_store,
                runtime_meshes: runtime_meshes.as_deref(),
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
    material_bind_groups.cleanup_stale(
        &live_materials,
        crate::draw::TextureUsers {
            materials: material_store.as_deref(),
            authored: authored_assets.as_deref(),
            objects: object_materials.as_deref(),
        },
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
}
