use super::*;

/// Runs in PreRender. Selects the highest-priority enabled camera and uploads
/// its view/projection matrices to the GPU uniform buffer.
pub fn prepare_camera_uniforms(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D), Active>,
    buffers: Option<Res<BufferStore>>,
    uploads: Option<ResMut<FrameUploadBatch>>,
    camera_buf: Option<ResMut<CameraUniformBuffer>>,
) {
    let (Some(buffers), Some(mut uploads), Some(mut camera_buf)) = (buffers, uploads, camera_buf)
    else {
        return;
    };

    let Some((camera, transform)) = cameras
        .iter()
        .filter(|(c, _)| c.enabled)
        .max_by_key(|(c, _)| c.priority)
    else {
        return;
    };

    camera_buf.queue_upload(&mut uploads, &buffers, &camera_uniforms(camera, transform));
}

/// Runs in PreRender after frustum culling. Iterates visible entities, checks
/// material type, and builds sorted draw lists for each pass.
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
    mut draw_lists: ResMut<DrawLists>,
    gpu_resources: CollectDrawGpuResources<'_>,
    scene_resources: CollectDrawSceneResources<'_>,
) {
    draw_lists.clear();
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
    ) = gpu_resources;
    let (material_store, vertex_overrides, skinned_gpu_store, instance_buffer, indirect_draws) =
        scene_resources;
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
    )
    else {
        return;
    };
    let mut live_entities: HashSet<Entity> = HashSet::new();
    let mut live_materials = HashSet::new();
    let mut live_skinned_entities: HashSet<Entity> = HashSet::new();

    for (entity, transform, mesh_filter, renderer, skinned_renderer, crossfade, lod_index) in
        renderables.iter()
    {
        if skinned_renderer.is_some() {
            continue;
        }
        if !renderer.enabled {
            continue;
        }
        if !visibility.test(entity.index()) {
            continue;
        }

        let Some(material_store) = material_store.as_ref() else {
            tracing::warn!(
                "collect_draw_lists: skipping entity {:?} because MaterialStore is missing",
                entity
            );
            continue;
        };

        let Some(material) = material_store.material(renderer.material) else {
            // Fires every frame while a referenced material has not finished
            // loading; trace keeps it off the editor console.
            tracing::trace!(
                "collect_draw_lists: skipping entity {:?} with missing or unsupported material {:?}",
                entity,
                renderer.material
            );
            continue;
        };
        let material_info = material.pass_info();
        let list = DrawListKind::for_material(material_info.pipeline, material_info.passes);
        let is_transparent = material_info.passes.contains(MaterialPassMask::TRANSPARENT);
        if !is_transparent && !material_info.passes.contains(list.required_pass()) {
            continue;
        }
        let Some(material_bind_group) = material_bind_groups.get_or_update(
            renderer.material,
            material,
            &gpu,
            &mut buffers,
            &mut bind_groups,
            &mut textures,
            &mut runtime_textures,
            &mut samplers,
            default_materials.layout_for_pipeline(material_info.pipeline),
            default_materials.white_texture,
        ) else {
            tracing::debug!(
                "collect_draw_lists: skipping entity {:?} because material {:?} has no GPU binding",
                entity,
                renderer.material
            );
            continue;
        };
        let material_bind_groups =
            MaterialPassBindGroups::for_passes(material_info.passes, material_bind_group);

        let lod_level = lod_index.map(|l| l.0).unwrap_or(0);
        let selected_mesh = mesh_filter.lod_mesh(lod_level);
        let bounds_mesh = selected_mesh.get().or_else(|| mesh_filter.mesh.get());
        let Some(bounds_mesh) = bounds_mesh else {
            continue;
        };
        let (bounds_center, bounds_radius) = bounding_sphere(&bounds_mesh.bounds, transform);
        let Some(gpu_mesh) = resolve_lod_gpu_mesh(
            mesh_filter,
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
            &gpu,
            &mut buffers,
            &mut uploads,
            &mut bind_groups,
            default_materials.model_layout,
            &model_matrix,
        );
        let vertex_buffer_override = vertex_overrides
            .as_ref()
            .and_then(|overrides| overrides.get(entity));
        live_entities.insert(entity);
        live_materials.insert(renderer.material);

        let command = DrawCommand {
            entity_index: entity.index(),
            material_id: renderer.material,
            gpu_mesh,
            vertex_buffer_override,
            model_matrix,
            bounds_center,
            bounds_radius,
            material_bind_groups,
            model_bind_group,
            alpha_mode: material_info.alpha_mode,
            pipeline_kind: material_info.pipeline,
            material_passes: material_info.passes,
            casts_shadows: renderer.casts_shadows,
            indirect_args_offset: None,
            sort_key: if is_transparent {
                SortKey::encode_transparent(
                    renderer.sort_layer,
                    renderer.sort_order,
                    0.0,
                    entity.index(),
                )
            } else {
                SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
            },
            crossfade: crossfade.map(|c| c.0 != 0.0).unwrap_or(false),
            double_sided: material.double_sided(),
        };

        push_draw_command(&mut draw_lists, command, list);
    }
    if let Some(mut skinned_gpu_store) = skinned_gpu_store {
        for (entity, transform, mesh_filter, renderer, skinned_renderer, crossfade) in
            skinned_renderables.iter()
        {
            if !renderer.enabled {
                continue;
            }
            if !visibility.test(entity.index()) {
                continue;
            }

            let Some(material_store) = material_store.as_ref() else {
                tracing::warn!(
                    "collect_draw_lists: skipping skinned entity {:?} because MaterialStore is missing",
                    entity
                );
                continue;
            };

            let Some(material) = material_store.material(renderer.material) else {
                // Per-frame while the skinned material is still loading.
                tracing::debug!(
                    "collect_draw_lists: skipping skinned entity {:?} with missing or unsupported material {:?}",
                    entity,
                    renderer.material
                );
                continue;
            };
            let material_info = material.pass_info();
            let list = DrawListKind::for_material(material_info.pipeline, material_info.passes);
            let is_transparent = material_info.passes.contains(MaterialPassMask::TRANSPARENT);
            if !is_transparent && !material_info.passes.contains(list.required_pass()) {
                continue;
            }
            let Some(material_bind_group) = material_bind_groups.get_or_update(
                renderer.material,
                material,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                &mut textures,
                &mut runtime_textures,
                &mut samplers,
                default_materials.layout_for_pipeline(material_info.pipeline),
                default_materials.white_texture,
            ) else {
                // Per-frame until the skinned material acquires a GPU binding.
                tracing::debug!(
                    "collect_draw_lists: skipping skinned entity {:?} because material {:?} has no GPU binding",
                    entity,
                    renderer.material
                );
                continue;
            };
            let material_bind_groups =
                MaterialPassBindGroups::for_passes(material_info.passes, material_bind_group);

            let Some(mesh) = mesh_filter.mesh.get() else {
                continue;
            };
            let (bounds_center, bounds_radius) = bounding_sphere(&mesh.bounds, transform);
            let Some(gpu_mesh) = mesh_gpu_store
                .get_or_upload(&mesh_filter.mesh, &gpu, &mut buffers)
                .cloned()
            else {
                continue;
            };
            let skinned_vertex_buffer = if let Some(prepared) =
                skinned_gpu_store.get_current(entity, &mesh, skinned_renderer.geometry_revision())
            {
                prepared
            } else {
                let Some(vertex_bytes) = skinned_renderer.build_vertex_bytes(mesh.as_ref()) else {
                    skinned_gpu_store.remove(entity, &mut buffers);
                    tracing::warn!(
                        "collect_draw_lists: skipping skinned entity {:?} because skinning data does not match the mesh",
                        entity
                    );
                    continue;
                };
                let Some(uploaded) = skinned_gpu_store.upload(
                    entity,
                    Arc::clone(&mesh),
                    skinned_renderer,
                    gpu_mesh.vertex_buffer,
                    &vertex_bytes,
                    &gpu,
                    &mut buffers,
                    &mut uploads,
                ) else {
                    continue;
                };
                uploaded
            };
            live_skinned_entities.insert(entity);
            let model_matrix = Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation,
                transform.position,
            );
            let model_bind_group = model_bind_groups.get_or_update(
                entity,
                &gpu,
                &mut buffers,
                &mut uploads,
                &mut bind_groups,
                default_materials.model_layout,
                &model_matrix,
            );
            live_entities.insert(entity);
            live_materials.insert(renderer.material);

            let command = DrawCommand {
                entity_index: entity.index(),
                material_id: renderer.material,
                gpu_mesh,
                vertex_buffer_override: Some(skinned_vertex_buffer),
                model_matrix,
                bounds_center,
                bounds_radius,
                material_bind_groups,
                model_bind_group,
                alpha_mode: material_info.alpha_mode,
                pipeline_kind: material_info.pipeline,
                material_passes: material_info.passes,
                casts_shadows: renderer.casts_shadows,
                indirect_args_offset: None,
                sort_key: if is_transparent {
                    SortKey::encode_transparent(
                        renderer.sort_layer,
                        renderer.sort_order,
                        0.0,
                        entity.index(),
                    )
                } else {
                    SortKey::encode(renderer.sort_layer, renderer.sort_order, 0, entity.index())
                },
                crossfade: crossfade.map(|c| c.0 != 0.0).unwrap_or(false),
                double_sided: material.double_sided(),
            };

            push_draw_command(&mut draw_lists, command, list);
        }
        skinned_gpu_store.cleanup_stale(&live_skinned_entities, &mut buffers);
    }
    model_bind_groups.cleanup_stale(&live_entities, &mut buffers, &mut bind_groups);
    material_bind_groups.cleanup_stale(
        &live_materials,
        material_store.as_deref(),
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    draw_lists.sort();
    if let Some(mut instance_buffer) = instance_buffer {
        draw_lists.rebuild_instance_buffer(&mut instance_buffer);
    }
    // The indirect args buffer is allocated with INDIRECT usage, which requires
    // the INDIRECT_EXECUTION downlevel flag. On devices that lack it (e.g. the
    // iOS Simulator) skip building it; the draw features fall back to direct
    // draws under the same capability check.
    if let Some(mut indirect_draws) = indirect_draws {
        if gpu.supports_multi_draw_indirect() {
            draw_lists.rebuild_indirect_draws(&mut indirect_draws);
            let _ = indirect_draws.upload(&gpu, &mut buffers, &mut uploads);
        }
    }
}
