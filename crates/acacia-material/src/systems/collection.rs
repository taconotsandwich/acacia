use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_mesh::Mesh;
use acacia_render::sort_key::bias_order;

pub(super) struct CollectionResources<'a> {
    pub gpu: &'a GpuDevice,
    pub buffers: &'a mut BufferStore,
    pub uploads: &'a mut FrameUploadBatch,
    pub bind_groups: &'a mut BindGroupStore,
    pub textures: &'a mut TextureStore,
    pub samplers: &'a mut SamplerCache,
    pub mesh_gpu_store: &'a mut MeshGpuStore,
    pub runtime_meshes: Option<&'a acacia_render3d::RuntimeMeshRegistry>,
    pub material_bind_groups: &'a mut MaterialBindGroupStore,
    pub default_materials: &'a DefaultMaterialBindGroups,
    pub material_store: Option<&'a MaterialStore>,
    pub profiles: Option<&'a crate::DiffusionProfileTable>,
    pub authored_materials: Option<&'a AuthoredMaterialGpuStore>,
    pub object_materials: Option<&'a ObjectMaterialStore>,
    pub vertex_overrides: Option<&'a MeshVertexOverrideStore>,
    pub graph_resources: Option<GraphDrawPreparation<'a>>,
    pub draw_lists: &'a mut DrawLists,
    pub live_materials: &'a mut HashSet<MaterialId>,
}

pub(super) struct MeshCollectInput<'a> {
    pub kind_label: &'static str,
    pub entity: Entity,
    pub transform: &'a WorldTransform3D,
    pub mesh_filter: &'a MeshFilter,
    pub renderer: &'a MeshRenderer,
    pub crossfade: bool,
    pub visible: bool,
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

/// The mesh a skinned entity draws: a LOD level of its base mesh, or the
/// base mesh itself.
struct SkinnedLevel<'a> {
    mesh: Arc<Mesh>,
    /// For a LOD level, the base vertex each of its vertices reads the
    /// renderer's inputs from.
    source_vertices: Option<&'a [u32]>,
    gpu_mesh: GpuMesh,
}

/// The mesh a skinned entity with base mesh `base`, deformed by `renderer`,
/// draws at LOD `level`: `base` at level 0, else `base`'s `lods[level - 1]`.
/// That level's mesh needs to be uploaded and its source vertices to map it
/// onto `base` for `renderer` ([`SkinnedMeshGpuStore::maps_level`]); until
/// then, and without LOD meshes, the entity draws `base`.
fn skinned_level<'a>(
    res: &mut CollectionResources<'_>,
    mesh_filter: &MeshFilter,
    renderer: &SkinnedMeshRenderer,
    base: &'a Arc<Mesh>,
    level: u8,
) -> Option<SkinnedLevel<'a>> {
    let selected = acacia_render3d::engine::mesh_filter_lod_mesh(mesh_filter, level);
    if selected.id() != acacia_render3d::engine::mesh_filter_handle(mesh_filter).id()
        && let Some(lod) = usize::from(level)
            .checked_sub(1)
            .and_then(|index| acacia_mesh::engine::lods(base).get(index))
        && let Some(mesh) = selected.get()
        && SkinnedMeshGpuStore::maps_level(renderer, base, &mesh, &lod.source_vertices)
        && let Some(gpu_mesh) = res
            .mesh_gpu_store
            .get_or_upload(selected, res.gpu, res.buffers)
            .cloned()
    {
        return Some(SkinnedLevel {
            mesh,
            source_vertices: Some(&lod.source_vertices),
            gpu_mesh,
        });
    }
    let gpu_mesh = res
        .mesh_gpu_store
        .get_or_upload(
            acacia_render3d::engine::mesh_filter_handle(mesh_filter),
            res.gpu,
            res.buffers,
        )
        .cloned()?;
    Some(SkinnedLevel {
        mesh: Arc::clone(base),
        source_vertices: None,
        gpu_mesh,
    })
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
    pub shadow_casting_mode: acacia_core::ShadowCastingMode,
    /// The renderer's sort layer index, the key's layer bits.
    pub sort_layer: u8,
    /// The renderer's sort order biased to `u16`, the key's order bits.
    pub sort_order: u16,
}

impl DrawMeta {
    fn new(
        material_id: MaterialId,
        shadow_casting_mode: acacia_core::ShadowCastingMode,
        sort_layer: SortLayer,
        sort_order: SortOrder,
    ) -> Self {
        Self {
            material_id,
            shadow_casting_mode,
            sort_layer: sort_layer.index(),
            sort_order: bias_order(sort_order),
        }
    }
}

impl From<&MeshRenderer> for DrawMeta {
    fn from(renderer: &MeshRenderer) -> Self {
        Self::new(
            renderer.material(),
            renderer.shadow_casting_mode(),
            renderer.sort_layer(),
            renderer.sort_order(),
        )
    }
}

pub(super) fn encode_sort_key(sort_layer: u8, sort_order: u16, entity_index: u32) -> SortKey {
    SortKey::encode(sort_layer, sort_order, 0, entity_index)
}

pub(super) struct PreparedDrawEmit<'a> {
    pub entity: Entity,
    pub meta: DrawMeta,
    pub prepared: PreparedRendererMaterial,
    pub gpu_mesh: GpuMesh,
    pub vertex_buffer_override: Option<GpuBufferId>,
    pub previous_vertex_buffer: Option<GpuBufferId>,
    pub moving: bool,
    pub model_matrix: Mat4,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub slot: u32,
    pub crossfade: bool,
    pub visible: bool,
    pub draw_lists: &'a mut DrawLists,
    pub shadow_casters: Option<&'a mut crate::shadow_feature::ShadowCasters>,
}

pub(super) fn emit_prepared_draw(emit: PreparedDrawEmit<'_>) {
    emit_lod_draws(emit, None);
}

/// Whether `prepared` draws through a pipeline whose `LOD_CROSSFADE` variant
/// dithers: the lit, stylized and PBR shaders do, authored PBR surfaces
/// included; unlit shaders and explicit authored passes draw every pixel.
fn dithers_lod(prepared: &PreparedRendererMaterial) -> bool {
    matches!(
        prepared,
        PreparedRendererMaterial::Builtin(draw) if draw.pipeline_override.is_none() && matches!(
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
    let incoming_slot = emit.slot;
    emit_lod_draws_with_slot(emit, incoming.map(|lod| (lod, incoming_slot)));
}

pub(super) fn emit_lod_draws_with_slot(emit: PreparedDrawEmit<'_>, incoming: Option<(IncomingLod, u32)>) {
    let incoming = incoming.filter(|_| dithers_lod(&emit.prepared));
    let sort_key = encode_sort_key(emit.meta.sort_layer, emit.meta.sort_order, emit.entity.index());
    match emit.prepared {
        PreparedRendererMaterial::Builtin(prepared) => {
            let draw =
                |gpu_mesh: GpuMesh, bounds_center: Vec3, bounds_radius: f32, slot: u32, _lod_fade: f32| DrawCommand {
                    entity_index: emit.entity.index(),
                    material_id: emit.meta.material_id,
                    gpu_mesh,
                    vertex_buffer_override: emit.vertex_buffer_override,
                    model_matrix: emit.model_matrix,
                    bounds_center,
                    bounds_radius,
                    material_bind_groups: prepared.material_bind_groups,
                    slot,
                    previous_vertex_buffer: emit.previous_vertex_buffer,
                    moving: emit.moving,
                    alpha_mode: prepared.alpha_mode,
                    pipeline_kind: prepared.pipeline_kind,
                    shader: prepared.shader.clone(),
                    material_passes: prepared.material_passes,
                    shadow_casting_mode: emit.meta.shadow_casting_mode,
                    sort_key,
                    crossfade: emit.crossfade,
                    double_sided: prepared.double_sided,
                    instances: None,
                    pipeline_override: prepared.pipeline_override,
                    #[cfg(test)]
                    lod_fade: _lod_fade,
                };
            let lod_fade = incoming.as_ref().map_or(0.0, |(lod, _)| lod.crossfade);
            let command = draw(
                emit.gpu_mesh,
                emit.bounds_center,
                emit.bounds_radius,
                emit.slot,
                lod_fade,
            );
            if let Some(casters) = emit.shadow_casters {
                casters.capture(&command);
            }
            if emit.visible {
                push_draw_command(emit.draw_lists, command, prepared.list);
                if let Some((lod, incoming_slot)) = incoming {
                    let command = draw(
                        lod.gpu_mesh,
                        lod.bounds_center,
                        lod.bounds_radius,
                        incoming_slot,
                        -lod.crossfade,
                    );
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
                    entity: emit.entity,
                    material_id: emit.meta.material_id,
                    gpu_mesh: emit.gpu_mesh,
                    vertex_buffer_override: emit.vertex_buffer_override,
                    model_matrix: emit.model_matrix,
                    bounds_center: emit.bounds_center,
                    bounds_radius: emit.bounds_radius,
                    slot: emit.slot,
                    sort_layer: emit.meta.sort_layer,
                    sort_order: emit.meta.sort_order,
                    crossfade: emit.crossfade,
                    instances: None,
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
    mesh_filter: &MeshFilter,
    transform: &WorldTransform3D,
    lod: MeshLod,
) -> Option<IncomingLod> {
    if lod.crossfade == 0.0 {
        return None;
    }
    // Level `L + 1` draws `lod_meshes[L]`; a level past them has no coarser
    // mesh to fade toward.
    let handle = acacia_render3d::engine::mesh_filter_lod_meshes(mesh_filter).get(usize::from(lod.level))?;
    let mesh = handle.get()?;
    let gpu_mesh = res
        .mesh_gpu_store
        .get_or_upload(handle, res.gpu, res.buffers)
        .cloned()?;
    let (bounds_center, bounds_radius) = bounding_sphere(&mesh.bounds(), transform);
    Some(IncomingLod {
        gpu_mesh,
        bounds_center,
        bounds_radius,
        crossfade: lod.crossfade,
    })
}

pub(super) fn collect_mesh_entity(
    res: &mut CollectionResources<'_>,
    table: &mut InstanceTable,
    input: MeshCollectInput<'_>,
    lod: MeshLod,
) {
    let Some(slot) = table.slot_of(input.entity) else {
        return;
    };
    let Some(prepared) = prepare_material_draw(
        input.kind_label,
        input.entity,
        input.renderer.material(),
        res.material_store,
        res.profiles,
        res.authored_materials,
        res.object_materials,
        res.material_bind_groups,
        res.gpu,
        res.buffers,
        res.bind_groups,
        res.textures,
        res.samplers,
        res.default_materials,
        res.graph_resources.as_mut(),
    ) else {
        table.clear_crossfade(input.entity);
        return;
    };
    res.live_materials.insert(input.renderer.material());

    // A vertex override holds deformed vertices of the primary mesh (static
    // morphs, cloth), so an entity with one draws the primary mesh's indices
    // at every level and never draws another level over them.
    let vertex_buffer_override = res.vertex_overrides.and_then(|o| o.get(input.entity));
    let (bounds_mesh, gpu_mesh, is_runtime) =
        if let Some(runtime_handle) = acacia_render3d::engine::mesh_filter_runtime_handle(input.mesh_filter) {
            let Some(registry) = res.runtime_meshes else {
                table.clear_crossfade(input.entity);
                return;
            };
            let Some(bounds_mesh) = registry.get(runtime_handle).map(|entry| Arc::clone(entry.mesh())) else {
                table.clear_crossfade(input.entity);
                return;
            };
            let Some(gpu_mesh) = res
                .mesh_gpu_store
                .get_or_upload_runtime(runtime_handle, registry, res.gpu, res.buffers)
                .cloned()
            else {
                table.clear_crossfade(input.entity);
                return;
            };
            (bounds_mesh, gpu_mesh, true)
        } else {
            let primary = acacia_render3d::engine::mesh_filter_handle(input.mesh_filter);
            let selected_mesh = match vertex_buffer_override {
                Some(_) => primary,
                None => acacia_render3d::engine::mesh_filter_lod_mesh(input.mesh_filter, lod.level),
            };
            let Some(bounds_mesh) = selected_mesh.get().or_else(|| primary.get()) else {
                table.clear_crossfade(input.entity);
                return;
            };
            let gpu_mesh = match vertex_buffer_override {
                Some(_) => res
                    .mesh_gpu_store
                    .get_or_upload(selected_mesh, res.gpu, res.buffers)
                    .cloned(),
                None => resolve_lod_gpu_mesh(input.mesh_filter, lod.level, res.mesh_gpu_store, res.gpu, res.buffers),
            };
            let Some(gpu_mesh) = gpu_mesh else {
                table.clear_crossfade(input.entity);
                return;
            };
            (bounds_mesh, gpu_mesh, false)
        };
    let (bounds_center, bounds_radius) = bounding_sphere(&bounds_mesh.bounds(), input.transform);
    let model_matrix = Mat4::from_scale_rotation_translation(
        input.transform.scale(),
        input.transform.rotation(),
        input.transform.position(),
    );
    let moving = table.is_moving(slot);
    let incoming = if input.visible && !is_runtime && vertex_buffer_override.is_none() && dithers_lod(&prepared) {
        incoming_lod(res, input.mesh_filter, input.transform, lod).and_then(|incoming| {
            table
                .set_crossfade(input.entity, incoming.crossfade)
                .map(|s| (incoming, s))
        })
    } else {
        None
    };
    if incoming.is_none() {
        table.clear_crossfade(input.entity);
    }

    emit_lod_draws_with_slot(
        PreparedDrawEmit {
            entity: input.entity,
            meta: input.renderer.into(),
            prepared,
            gpu_mesh,
            vertex_buffer_override,
            previous_vertex_buffer: None,
            moving,
            model_matrix,
            bounds_center,
            bounds_radius,
            slot,
            crossfade: input.crossfade,
            visible: input.visible,
            draw_lists: res.draw_lists,
            shadow_casters: input.shadow_casters,
        },
        incoming,
    );
}

/// Collects a skinned entity's draw at LOD `lod_level`. Its deformed
/// vertices belong to one level, so it never crossfades between levels.
pub(super) fn collect_skinned_entity(
    res: &mut CollectionResources<'_>,
    table: &InstanceTable,
    skinned_gpu_store: &mut SkinnedMeshGpuStore,
    live_skinned_entities: &mut HashSet<Entity>,
    skinned_renderer: &SkinnedMeshRenderer,
    input: MeshCollectInput<'_>,
    lod_level: u8,
) {
    let Some(slot) = table.slot_of(input.entity) else {
        return;
    };
    let Some(prepared) = prepare_material_draw(
        input.kind_label,
        input.entity,
        input.renderer.material(),
        res.material_store,
        res.profiles,
        res.authored_materials,
        res.object_materials,
        res.material_bind_groups,
        res.gpu,
        res.buffers,
        res.bind_groups,
        res.textures,
        res.samplers,
        res.default_materials,
        res.graph_resources.as_mut(),
    ) else {
        return;
    };
    res.live_materials.insert(input.renderer.material());

    let runtime_handle = acacia_render3d::engine::mesh_filter_runtime_handle(input.mesh_filter);
    let Some(base) = acacia_render3d::engine::mesh_filter_resolve_mesh(input.mesh_filter, res.runtime_meshes) else {
        return;
    };
    let (bounds_center, bounds_radius) =
        render_bounding_sphere(&base.bounds(), input.transform, Some(skinned_renderer));
    let Some(level) = (if let Some(handle) = runtime_handle {
        res.runtime_meshes
            .and_then(|registry| {
                res.mesh_gpu_store
                    .get_or_upload_runtime(handle, registry, res.gpu, res.buffers)
                    .cloned()
            })
            .map(|gpu_mesh| SkinnedLevel {
                mesh: Arc::clone(&base),
                source_vertices: None,
                gpu_mesh,
            })
    } else {
        skinned_level(res, input.mesh_filter, skinned_renderer, &base, lod_level)
    }) else {
        return;
    };
    let skinned_vertex_buffer = if let Some(prepared) = skinned_gpu_store.get_current(
        input.entity,
        &level.mesh,
        acacia_render3d::engine::skinned_mesh_geometry_revision(skinned_renderer),
    ) {
        prepared
    } else {
        let Some(prepared) = skinned_gpu_store.prepare(
            input.entity,
            &base,
            Arc::clone(&level.mesh),
            level.source_vertices,
            skinned_renderer,
            level.gpu_mesh.vertex_buffer,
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
        input.transform.scale(),
        input.transform.rotation(),
        input.transform.position(),
    );
    let previous_vertex_buffer = skinned_gpu_store.previous_vertices(input.entity);
    let moving = skinned_moving(table.is_moving(slot), previous_vertex_buffer.is_some());

    emit_prepared_draw(PreparedDrawEmit {
        entity: input.entity,
        meta: input.renderer.into(),
        prepared,
        gpu_mesh: level.gpu_mesh,
        vertex_buffer_override: Some(skinned_vertex_buffer),
        previous_vertex_buffer,
        moving,
        model_matrix,
        bounds_center,
        bounds_radius,
        slot,
        crossfade: false,
        visible: input.visible,
        draw_lists: res.draw_lists,
        shadow_casters: input.shadow_casters,
    });
}

pub(super) fn skinned_moving(table_moving: bool, has_previous_vertices: bool) -> bool {
    table_moving || has_previous_vertices
}

pub(super) fn collect_billboard_entity(
    res: &mut CollectionResources<'_>,
    table: &InstanceTable,
    billboard_quad: &mut BillboardQuadGpuMesh,
    entity: Entity,
    transform: &WorldTransform3D,
    renderer: &BillboardRenderer,
) {
    let Some(slot) = table.slot_of(entity) else {
        return;
    };
    let Some(prepared) = prepare_material_draw(
        "billboard",
        entity,
        renderer.material(),
        res.material_store,
        res.profiles,
        res.authored_materials,
        res.object_materials,
        res.material_bind_groups,
        res.gpu,
        res.buffers,
        res.bind_groups,
        res.textures,
        res.samplers,
        res.default_materials,
        res.graph_resources.as_mut(),
    ) else {
        return;
    };
    res.live_materials.insert(renderer.material());
    let Some(gpu_mesh) = billboard_quad.get_or_upload(res.gpu, res.buffers).cloned() else {
        return;
    };
    let record = table.record(slot);
    let model_matrix = Mat4::from_cols_array_2d(&record.model_matrix);
    let radius = record.bounds_radius;
    let moving = table.is_moving(slot);

    emit_prepared_draw(PreparedDrawEmit {
        entity,
        meta: DrawMeta::new(
            renderer.material(),
            acacia_core::ShadowCastingMode::Off,
            renderer.sort_layer(),
            renderer.sort_order(),
        ),
        prepared,
        gpu_mesh,
        vertex_buffer_override: None,
        previous_vertex_buffer: None,
        moving,
        model_matrix,
        bounds_center: transform.position(),
        bounds_radius: radius,
        slot,
        crossfade: false,
        visible: true,
        draw_lists: res.draw_lists,
        shadow_casters: None,
    });
}
