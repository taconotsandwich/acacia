use super::*;

pub(super) struct CollectionResources<'a> {
    pub gpu: &'a GpuDevice,
    pub buffers: &'a mut BufferStore,
    pub uploads: &'a mut FrameUploadBatch,
    pub bind_groups: &'a mut BindGroupStore,
    pub textures: &'a mut TextureStore,
    pub runtime_textures: &'a mut Tex2DRegistry,
    pub samplers: &'a mut SamplerCache,
    pub mesh_gpu_store: &'a mut MeshGpuStore,
    pub model_bind_groups: &'a mut ModelBindGroupStore,
    pub material_bind_groups: &'a mut MaterialBindGroupStore,
    pub default_materials: &'a DefaultMaterialBindGroups,
    pub material_store: Option<&'a MaterialStore>,
    pub profiles: Option<&'a crate::DiffusionProfileTable>,
    pub authored_materials: Option<&'a AuthoredMaterialGpuStore>,
    pub vertex_overrides: Option<&'a MeshVertexOverrideStore>,
    pub instances: GpuBufferId,
    pub model_bg_layout: acacia_gpu::GpuBindGroupLayoutId,
    pub draw_lists: &'a mut DrawLists,
    pub live_entities: &'a mut HashSet<Entity>,
    pub live_materials: &'a mut HashSet<MaterialId>,
}

pub(super) struct MeshCollectInput<'a> {
    pub kind_label: &'static str,
    pub entity: Entity,
    pub transform: &'a GlobalTransform3D,
    pub mesh_filter: &'a MeshFilter3D,
    pub renderer: &'a MeshRenderer3D,
    pub crossfade: bool,
    pub visible: bool,
    pub camera_pos: Option<Vec3>,
    pub shadow_casters: Option<&'a mut crate::shadow_feature::ShadowCasters>,
}

/// The LOD state `lod_select_system` wrote for a mesh entity.
#[derive(Clone, Copy)]
pub(super) struct MeshLod {
    /// The `LodIndex` level the entity draws.
    pub level: u8,
    /// The `LodCrossfade` factor: how far the entity has faded toward
    /// `level + 1`.
    pub crossfade: f32,
}

/// The next coarser LOD level of a crossfading mesh, drawn over the
/// entity's current level with the complementary dither.
pub(super) struct IncomingLod {
    pub gpu_mesh: GpuMesh,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    /// The entity's `LodCrossfade` factor.
    pub crossfade: f32,
}

pub(super) struct DrawMeta {
    pub material_id: MaterialId,
    pub casts_shadows: bool,
    pub sort_layer: u8,
    pub sort_order: u16,
}

impl From<&MeshRenderer3D> for DrawMeta {
    fn from(renderer: &MeshRenderer3D) -> Self {
        Self {
            material_id: renderer.material,
            casts_shadows: renderer.casts_shadows,
            sort_layer: renderer.sort_layer,
            sort_order: renderer.sort_order,
        }
    }
}

pub(super) fn encode_sort_key(
    is_transparent: bool,
    sort_layer: u8,
    sort_order: u16,
    camera_distance: f32,
    entity_index: u32,
) -> SortKey {
    if is_transparent {
        SortKey::encode_transparent(sort_layer, sort_order, camera_distance, entity_index)
    } else {
        SortKey::encode(sort_layer, sort_order, 0, entity_index)
    }
}

pub(super) struct PreparedDrawEmit<'a> {
    pub entity_index: u32,
    pub meta: DrawMeta,
    pub prepared: PreparedRendererMaterial,
    pub gpu_mesh: GpuMesh,
    pub vertex_buffer_override: Option<GpuBufferId>,
    pub previous_vertex_buffer: Option<GpuBufferId>,
    pub moving: bool,
    pub model_matrix: Mat4,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub model_bind_group: GpuBindGroupId,
    pub crossfade: bool,
    pub camera_distance: f32,
    pub visible: bool,
    pub draw_lists: &'a mut DrawLists,
    pub shadow_casters: Option<&'a mut crate::shadow_feature::ShadowCasters>,
}

pub(super) fn emit_prepared_draw(emit: PreparedDrawEmit<'_>) {
    emit_lod_draws(emit, None);
}

/// Whether `prepared` draws through a pipeline whose `LOD_CROSSFADE` variant
/// dithers: the lit, stylized and PBR shaders do; unlit and authored ones
/// draw every pixel.
fn dithers_lod(prepared: &PreparedRendererMaterial) -> bool {
    matches!(
        prepared,
        PreparedRendererMaterial::Builtin(draw) if matches!(
            draw.pipeline_kind,
            MaterialPipelineKind::Lit | MaterialPipelineKind::Stylized | MaterialPipelineKind::Pbr
        )
    )
}

/// Emits `emit`'s draw and, when its material [`dithers_lod`], `incoming` as
/// a second draw of the next coarser level over it. The current level
/// dithers away the `crossfade` share of its pixels and the incoming level
/// draws exactly those, so the entity covers each pixel once while it
/// crossfades. Only the current level casts shadows. A material that does
/// not dither draws the current level alone, with nothing dithered.
pub(super) fn emit_lod_draws(emit: PreparedDrawEmit<'_>, incoming: Option<IncomingLod>) {
    let incoming = incoming.filter(|_| dithers_lod(&emit.prepared));
    let is_transparent = matches!(
        &emit.prepared,
        PreparedRendererMaterial::Builtin(prepared) if prepared.is_transparent
    );
    let sort_key = encode_sort_key(
        is_transparent,
        emit.meta.sort_layer,
        emit.meta.sort_order,
        emit.camera_distance,
        emit.entity_index,
    );
    match emit.prepared {
        PreparedRendererMaterial::Builtin(prepared) => {
            let draw = |gpu_mesh: GpuMesh, bounds_center: Vec3, bounds_radius: f32, lod_fade: f32| DrawCommand {
                entity_index: emit.entity_index,
                material_id: emit.meta.material_id,
                gpu_mesh,
                vertex_buffer_override: emit.vertex_buffer_override,
                model_matrix: emit.model_matrix,
                bounds_center,
                bounds_radius,
                material_bind_groups: prepared.material_bind_groups,
                model_bind_group: emit.model_bind_group,
                previous_vertex_buffer: emit.previous_vertex_buffer,
                moving: emit.moving,
                alpha_mode: prepared.alpha_mode,
                pipeline_kind: prepared.pipeline_kind,
                material_passes: prepared.material_passes,
                casts_shadows: emit.meta.casts_shadows,
                indirect_args_offset: None,
                sort_key,
                crossfade: emit.crossfade,
                double_sided: prepared.double_sided,
                instances: None,
                lod_fade,
                instance_row: 0,
            };
            let lod_fade = incoming.as_ref().map_or(0.0, |lod| lod.crossfade);
            let command = draw(emit.gpu_mesh, emit.bounds_center, emit.bounds_radius, lod_fade);
            if let Some(casters) = emit.shadow_casters {
                casters.capture(&command);
            }
            if emit.visible {
                push_draw_command(emit.draw_lists, command, prepared.list);
                if let Some(lod) = incoming {
                    let command = draw(lod.gpu_mesh, lod.bounds_center, lod.bounds_radius, -lod.crossfade);
                    push_draw_command(emit.draw_lists, command, prepared.list);
                }
            }
        }
        PreparedRendererMaterial::Authored(prepared) => {
            if !emit.visible {
                return;
            }
            push_authored_draws(
                emit.draw_lists,
                prepared,
                AuthoredDrawSource {
                    entity_index: emit.entity_index,
                    material_id: emit.meta.material_id,
                    gpu_mesh: emit.gpu_mesh,
                    vertex_buffer_override: emit.vertex_buffer_override,
                    model_matrix: emit.model_matrix,
                    bounds_center: emit.bounds_center,
                    bounds_radius: emit.bounds_radius,
                    model_bind_group: emit.model_bind_group,
                    sort_layer: emit.meta.sort_layer,
                    sort_order: emit.meta.sort_order,
                    camera_distance: emit.camera_distance,
                    crossfade: emit.crossfade,
                },
            );
        }
    }
}

/// The next coarser level of a mesh crossfading at `lod`, once that level's
/// mesh is loaded and uploaded. A level past the mesh's LOD meshes, or one
/// still loading, leaves the current level to draw alone.
fn incoming_lod(
    res: &mut CollectionResources<'_>,
    mesh_filter: &MeshFilter3D,
    transform: &GlobalTransform3D,
    lod: MeshLod,
) -> Option<IncomingLod> {
    if lod.crossfade == 0.0 {
        return None;
    }
    let handle = mesh_filter.lod_meshes.get(usize::from(lod.level) + 1)?;
    let mesh = handle.get()?;
    let gpu_mesh = res
        .mesh_gpu_store
        .get_or_upload(handle, res.gpu, res.buffers)
        .cloned()?;
    let (bounds_center, bounds_radius) = bounding_sphere(&mesh.bounds, transform);
    Some(IncomingLod {
        gpu_mesh,
        bounds_center,
        bounds_radius,
        crossfade: lod.crossfade,
    })
}

pub(super) fn collect_mesh_entity(res: &mut CollectionResources<'_>, input: MeshCollectInput<'_>, lod: MeshLod) {
    let Some(prepared) = prepare_material_draw(
        input.kind_label,
        input.entity,
        input.renderer.material,
        res.material_store,
        res.profiles,
        res.authored_materials,
        res.material_bind_groups,
        res.gpu,
        res.buffers,
        res.bind_groups,
        res.textures,
        res.runtime_textures,
        res.samplers,
        res.default_materials,
    ) else {
        return;
    };

    let selected_mesh = input.mesh_filter.lod_mesh(lod.level);
    let bounds_mesh = selected_mesh.get().or_else(|| input.mesh_filter.mesh.get());
    let Some(bounds_mesh) = bounds_mesh else {
        return;
    };
    let (bounds_center, bounds_radius) = bounding_sphere(&bounds_mesh.bounds, input.transform);
    let Some(gpu_mesh) = resolve_lod_gpu_mesh(input.mesh_filter, lod.level, res.mesh_gpu_store, res.gpu, res.buffers)
    else {
        return;
    };
    let model_matrix = Mat4::from_scale_rotation_translation(
        input.transform.scale,
        input.transform.rotation,
        input.transform.position,
    );
    let model_bind_group = res.model_bind_groups.get_or_update(
        input.entity,
        ModelBindGroupUpdateResources {
            gpu: res.gpu,
            buffers: res.buffers,
            uploads: res.uploads,
            bind_groups: res.bind_groups,
            instances: res.instances,
        },
        res.model_bg_layout,
        &model_matrix,
    );
    let moving = res.model_bind_groups.is_moving(input.entity);
    let vertex_buffer_override = res.vertex_overrides.and_then(|o| o.get(input.entity));
    res.live_entities.insert(input.entity);
    res.live_materials.insert(input.renderer.material);
    // Deformed vertices belong to the current level's mesh, so an entity with
    // a vertex override never draws another level over them.
    let incoming = match vertex_buffer_override {
        Some(_) => None,
        None => incoming_lod(res, input.mesh_filter, input.transform, lod),
    };

    let camera_distance = input
        .camera_pos
        .map_or(0.0, |pos| input.transform.position.distance(pos));
    emit_lod_draws(
        PreparedDrawEmit {
            entity_index: input.entity.index(),
            meta: input.renderer.into(),
            prepared,
            gpu_mesh,
            vertex_buffer_override,
            previous_vertex_buffer: None,
            moving,
            model_matrix,
            bounds_center,
            bounds_radius,
            model_bind_group,
            crossfade: input.crossfade,
            camera_distance,
            visible: input.visible,
            draw_lists: res.draw_lists,
            shadow_casters: input.shadow_casters,
        },
        incoming,
    );
}

pub(super) fn collect_skinned_entity(
    res: &mut CollectionResources<'_>,
    skinned_gpu_store: &mut SkinnedMeshGpuStore,
    live_skinned_entities: &mut HashSet<Entity>,
    skinned_renderer: &SkinnedMeshRenderer3D,
    input: MeshCollectInput<'_>,
) {
    let Some(prepared) = prepare_material_draw(
        input.kind_label,
        input.entity,
        input.renderer.material,
        res.material_store,
        res.profiles,
        res.authored_materials,
        res.material_bind_groups,
        res.gpu,
        res.buffers,
        res.bind_groups,
        res.textures,
        res.runtime_textures,
        res.samplers,
        res.default_materials,
    ) else {
        return;
    };

    let Some(mesh) = input.mesh_filter.mesh.get() else {
        return;
    };
    let (bounds_center, bounds_radius) = render_bounding_sphere(&mesh.bounds, input.transform, Some(skinned_renderer));
    let Some(gpu_mesh) = res
        .mesh_gpu_store
        .get_or_upload(&input.mesh_filter.mesh, res.gpu, res.buffers)
        .cloned()
    else {
        return;
    };
    let skinned_vertex_buffer = if let Some(prepared) =
        skinned_gpu_store.get_current(input.entity, &mesh, skinned_renderer.geometry_revision())
    {
        prepared
    } else {
        let Some(prepared) = skinned_gpu_store.prepare(
            input.entity,
            Arc::clone(&mesh),
            skinned_renderer,
            gpu_mesh.vertex_buffer,
            res.gpu,
            res.buffers,
            res.uploads,
        ) else {
            return;
        };
        prepared
    };
    live_skinned_entities.insert(input.entity);
    let model_matrix = Mat4::from_scale_rotation_translation(
        input.transform.scale,
        input.transform.rotation,
        input.transform.position,
    );
    let model_bind_group = res.model_bind_groups.get_or_update(
        input.entity,
        ModelBindGroupUpdateResources {
            gpu: res.gpu,
            buffers: res.buffers,
            uploads: res.uploads,
            bind_groups: res.bind_groups,
            instances: res.instances,
        },
        res.model_bg_layout,
        &model_matrix,
    );
    let previous_vertex_buffer = skinned_gpu_store.previous_vertices(input.entity);
    let moving = res.model_bind_groups.is_moving(input.entity) || previous_vertex_buffer.is_some();
    res.live_entities.insert(input.entity);
    res.live_materials.insert(input.renderer.material);

    let camera_distance = input
        .camera_pos
        .map_or(0.0, |pos| input.transform.position.distance(pos));
    emit_prepared_draw(PreparedDrawEmit {
        entity_index: input.entity.index(),
        meta: input.renderer.into(),
        prepared,
        gpu_mesh,
        vertex_buffer_override: Some(skinned_vertex_buffer),
        previous_vertex_buffer,
        moving,
        model_matrix,
        bounds_center,
        bounds_radius,
        model_bind_group,
        crossfade: input.crossfade,
        camera_distance,
        visible: input.visible,
        draw_lists: res.draw_lists,
        shadow_casters: input.shadow_casters,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect_billboard_entity(
    res: &mut CollectionResources<'_>,
    billboard_quad: &mut BillboardQuadGpuMesh,
    entity: Entity,
    transform: &GlobalTransform3D,
    renderer: &BillboardRenderer,
    camera_transform: &GlobalTransform3D,
    camera_distance: f32,
    crossfade: bool,
) {
    let size = sanitized_size(renderer.size);
    let radius = size.x.max(size.y) * transform.scale.length().max(1.0) * 0.5;
    let Some(prepared) = prepare_material_draw(
        "billboard",
        entity,
        renderer.material,
        res.material_store,
        res.profiles,
        res.authored_materials,
        res.material_bind_groups,
        res.gpu,
        res.buffers,
        res.bind_groups,
        res.textures,
        res.runtime_textures,
        res.samplers,
        res.default_materials,
    ) else {
        return;
    };
    let Some(gpu_mesh) = billboard_quad.get_or_upload(res.gpu, res.buffers).cloned() else {
        return;
    };
    let model_matrix = billboard_model_matrix(transform.position, renderer.size, transform.scale, camera_transform);
    let model_bind_group = res.model_bind_groups.get_or_update(
        entity,
        ModelBindGroupUpdateResources {
            gpu: res.gpu,
            buffers: res.buffers,
            uploads: res.uploads,
            bind_groups: res.bind_groups,
            instances: res.instances,
        },
        res.model_bg_layout,
        &model_matrix,
    );
    let moving = res.model_bind_groups.is_moving(entity);
    res.live_entities.insert(entity);
    res.live_materials.insert(renderer.material);

    emit_prepared_draw(PreparedDrawEmit {
        entity_index: entity.index(),
        meta: DrawMeta {
            material_id: renderer.material,
            casts_shadows: false,
            sort_layer: renderer.sort_layer,
            sort_order: renderer.sort_order,
        },
        prepared,
        gpu_mesh,
        vertex_buffer_override: None,
        previous_vertex_buffer: None,
        moving,
        model_matrix,
        bounds_center: transform.position,
        bounds_radius: radius,
        model_bind_group,
        crossfade,
        camera_distance,
        visible: true,
        draw_lists: res.draw_lists,
        shadow_casters: None,
    });
}
