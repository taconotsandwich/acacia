use super::*;

#[cfg(test)]
#[path = "../tests/gpu_driven_unlit/live/mod.rs"]
mod tests;

/// Per-frame state published by [`build_gpu_driven_unlit_batches`] when the
/// live unlit forward pass is routed through the GPU-driven batch path this
/// frame. Carries the multi-batch cull parameters and the output-buffer
/// capacity a frustum-only `GpuCullFeature` needs.
///
/// Presence of this resource is the per-frame switch [`UnlitGpuCullFeature`]
/// reads to schedule the cull; **absent** (the default, and whenever routing
/// falls back to legacy) the cull feature adds nothing, so the live graph is
/// byte-for-byte the legacy graph.
#[derive(Clone, Copy, Debug)]
pub struct UnlitGpuDrivenState {
    /// Per-batch cull parameters (`batch_count`, `max_per_batch`).
    pub cull: MultiBatchCull,
    /// `GpuCullFeature::max_instances` sized so every batch's `visible_indices`
    /// segment fits (`required_cull_capacity()`, floored at 64 like the proof).
    pub max_instances: u32,
    /// A group-3 material bind group bound on the GPU-driven draw purely as a
    /// DUMMY to satisfy the bindless pipeline layout (which still lists the
    /// group-3 material layout for binding-index stability). The bindless
    /// fragment NO LONGER reads group 3 -- it derives `base_color` / `tiling` /
    /// `offset` / `alpha_cutoff` / `has_texture` per-instance from the group-3
    /// `MaterialParams` storage buffer -- so any valid material bind group works
    /// here and it need NOT be neutral. Captured by the producer from any
    /// eligible command (whose bind group is guaranteed to exist) before that
    /// command is removed from `draw_lists.unlit`.
    pub representative_material_bg: BindGroupHandle,
}

impl Resource for UnlitGpuDrivenState {}

/// Maps `entity_index` -> bindless material slot for the unlit draws routed
/// through the GPU-driven path this frame.
///
/// The generic instance buffer packs a content-hash discriminator into
/// `InstanceData::material_id` (see `instance_data_for_command`), but the
/// bindless unlit fragment indexes the dense `material_params` / bindless-texture
/// arrays by that field. `build_gpu_driven_unlit_batches` assigns those dense
/// slots, so it publishes this map and the camera collect rewrites the eligible
/// instances' `material_id` to their slot (via [`InstanceBuffer::remap_material_ids`])
/// before uploading `instance_data`. Absent whenever routing falls back to legacy.
#[derive(Clone, Debug, Default)]
pub struct BindlessInstanceSlots(pub std::collections::HashMap<u32, u32>);

impl Resource for BindlessInstanceSlots {}

/// Frustum-only multi-batch GPU cull for the live unlit forward pass.
///
/// A thin scheduler that, when [`UnlitGpuDrivenState`] is present this frame,
/// delegates to a frustum-only [`GpuCullFeature`] configured from it (so the
/// existing `gpu_cull` compute passes produce `instance_data` /
/// `visible_instances` / `indirect_args` for the `OpaqueUnlitFeature`
/// GPU-driven branch). When the resource is **absent** the feature adds nothing
/// to the graph, leaving the legacy pipeline byte-identical. Kept as a separate
/// feature (rather than a field on `GpuCullFeature`) so every existing
/// `GpuCullFeature` call site and its golden tests stay untouched.
pub struct UnlitGpuCullFeature;

impl RenderFeature for UnlitGpuCullFeature {
    fn id(&self) -> &'static str {
        "acacia::unlit_gpu_cull"
    }

    fn name(&self) -> &str {
        "Unlit GPU Cull"
    }

    fn description(&self) -> &str {
        "Frustum-only multi-batch GPU cull feeding the GPU-driven unlit forward pass"
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some(state) = world.get_resource::<UnlitGpuDrivenState>() else {
            // No GPU-driven unlit batches this frame: add nothing. The graph is
            // byte-for-byte the legacy graph.
            return;
        };
        GpuCullFeature {
            max_instances: state.max_instances,
            hiz_enabled: false,
            multi_batch: Some(state.cull),
            two_phase: None,
        }
        .build(graph, world);
    }
}

/// Collapse a 16-byte UUID into a stable 64-bit batch/material key. Hashing the
/// full bytes (rather than truncating to 64 bits) keeps distinct meshes /
/// materials in distinct batches; two inputs share a batch only when their
/// source UUIDs are identical.
pub(crate) fn stable_key(bytes: &[u8; 16]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// True when this unlit material's alpha mode renders on a GPU-driven-compatible
/// pipeline. The GPU-driven (and bindless) pipelines are built with
/// `depth_write_enabled: true` and `blend: None` -- exactly the legacy
/// `opaque_pipeline` and `cutoff_pipeline` states (which are identical to each
/// other; the cutoff discard happens in the fragment from the per-material
/// `alpha_cutoff`). So **opaque and cutoff** unlit draws are raster-equivalent
/// on the GPU-driven path and are eligible. **Blend** is NOT: it needs the
/// alpha-blending `blend_pipeline` + the depth-sorted transparent pass, which
/// the GPU-driven path does not provide, so blend draws stay on the legacy
/// (here: transparent) path.
///
/// Per-material `base_color` / `tiling` / `offset` / `alpha_cutoff` are now
/// reproduced byte-identically via the group-3 `MaterialParams` storage buffer,
/// so they no longer constrain eligibility (the old neutral-uniform gate is
/// gone).
fn is_gpu_driven_alpha_mode(material: &UnlitMaterial) -> bool {
    matches!(
        material.alpha_mode,
        AlphaMode::Opaque | AlphaMode::Cutoff(_)
    )
}

/// True when the bindless pipeline reproduces every authored property of this
/// material. It has one repeat+linear sampler for the whole texture array, its
/// per-material params do not carry UV rotation or runtime textures, and its
/// raster state always culls back faces. Authored deviations stay on the legacy
/// path, which binds the complete material state.
fn is_bindless_material_compatible(material: &UnlitMaterial) -> bool {
    material.base_color_sampler == TextureSampler::default()
        && material.uv_rotation == 0.0
        && !material.double_sided
        && material.albedo_runtime_texture.is_none()
}

/// Read-only LOD-aware lookup of the GPU mesh `collect_draw_lists` already
/// uploaded for this entity this frame. Mirrors `resolve_lod_gpu_mesh`'s
/// selection (LOD slot, then primary fallback) without mutating the store.
pub(crate) fn cached_lod_gpu_mesh(
    mesh_filter: &MeshFilter3D,
    level: u8,
    mesh_gpu_store: &MeshGpuStore,
) -> Option<GpuMesh> {
    let selected = mesh_filter.lod_mesh(level);
    if let Some(mesh) = mesh_gpu_store.get(selected.id()) {
        return Some(mesh.clone());
    }
    mesh_gpu_store.get(mesh_filter.mesh.id()).cloned()
}

/// Build the input-index set reported as ineligible and the corresponding set
/// of eligible draw-command entity indices.
pub(crate) fn build_eligible_entity_indices(
    ineligible: &[usize],
    entity_indices: &[u32],
) -> (HashSet<usize>, HashSet<u32>) {
    let ineligible_set: HashSet<usize> = ineligible.iter().copied().collect();
    let eligible_entity_indices: HashSet<u32> = entity_indices
        .iter()
        .enumerate()
        .filter(|(i, _)| !ineligible_set.contains(i))
        .map(|(_, &entity_index)| entity_index)
        .collect();
    (ineligible_set, eligible_entity_indices)
}

/// Capture the first forward material bind group from an eligible,
/// non-transparent draw command, preserving draw-list order.
pub(crate) fn representative_material_bind_group(
    draw_commands: &[DrawCommand],
    eligible_entity_indices: &HashSet<u32>,
) -> Option<BindGroupHandle> {
    draw_commands
        .iter()
        .filter(|cmd| !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT))
        .filter(|cmd| eligible_entity_indices.contains(&cmd.entity_index))
        .find_map(|cmd| cmd.material_bind_group_for(MaterialPassMask::FORWARD))
}

/// PreRender (exclusive) producer for the live GPU-driven unlit forward pass.
///
/// When [`GpuDrivenUnlitConfig`] is enabled, this gathers the frame's *visible
/// unlit opaque* draws, calls [`build_unlit_batches`] (which **partitions** them
/// into eligible batches + an `ineligible` leftover list), and -- when at least
/// one draw is eligible -- publishes the GPU-driven resources ([`GpuDrivenDraw`],
/// [`MultiBatchArgs`], [`BindlessTextures`], [`BindlessDraw`], the per-batch
/// [`InstanceBuffer`], and [`UnlitGpuDrivenState`]). It then **removes only the
/// eligible commands** from `draw_lists.unlit`, leaving the ineligible
/// leftovers in the list. The `OpaqueUnlitFeature` GPU-driven branch draws the
/// eligible batches in one `multi_draw_indexed_indirect` and then falls through
/// to the legacy per-entity loop, which now iterates only those leftovers, so
/// eligible (GPU-driven) and ineligible (legacy) unlit draws **coexist** in one
/// forward pass.
///
/// Falls back to the **pure legacy** path (removing any stale GPU-driven
/// resources and leaving the whole `draw_lists.unlit` intact, so the graph is
/// byte-identical) whenever:
///   * the config is absent or disabled, or
///   * there are no visible non-transparent unlit draws, or
///   * none of them is eligible (`build_unlit_batches` returns `None`), or
///   * a GPU resource needed to build the batches is unavailable, or
///   * a group-3 dummy material bind group cannot be resolved from an eligible
///     command (so the GPU-driven draw could not satisfy its pipeline layout).
///
/// Eligibility per draw: an [`UnlitMaterial`] whose alpha mode renders on the
/// GPU-driven pipeline (opaque OR cutoff -- see [`is_gpu_driven_alpha_mode`];
/// blend stays transparent), a `PositionNormalUv` mesh (enforced in
/// [`build_unlit_batches`]), a fully-uploaded albedo texture (or no texture,
/// `has_texture = 0`), and no per-entity vertex override. The per-material
/// `base_color` / `tiling` / `offset` / `alpha_cutoff` are reproduced exactly
/// via the group-3 `MaterialParams` storage buffer, so they no longer gate
/// eligibility. Because bindless uses one shared sampler and does not carry UV
/// rotation or runtime textures and always culls back faces, those settings
/// must remain at their defaults. Visible unlit draws that fail this test (e.g.
/// a blend material, an authored sampler or rotation, a runtime texture, a
/// double-sided material, a non-`PositionNormalUv` mesh, an unloaded albedo, or
/// a skinned, cloth, or morph vertex override) are reported back in
/// [`UnlitBatches::ineligible`] and stay on the legacy path.
///
/// Runs after `collect_draw_lists` / `extract_instance_buffer` (it is exclusive,
/// so it observes their output) and before the render graph is built. It
/// overwrites the CPU [`InstanceBuffer`] with the per-batch records the cull
/// consumes; the GPU `InstanceGpuBuffer` other passes bind (and the legacy
/// leftover draws use at group 2) was already uploaded by
/// `prepare_instance_buffer` earlier in PreRender, so lit/PBR/stylized draws --
/// and the unlit leftovers -- are unaffected.
pub fn build_gpu_driven_unlit_batches(world: &mut World) {
    let enabled = world
        .get_resource::<GpuDrivenUnlitConfig>()
        .map(|c| c.enabled)
        .unwrap_or(false);
    if !enabled {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // GPU-driven culling compacts draws into an INDIRECT args buffer and issues
    // multi-draw-indirect. Devices without the INDIRECT_EXECUTION downlevel flag
    // (e.g. the iOS Simulator) cannot allocate that buffer, so stay on the
    // legacy direct-draw path there.
    let supports_indirect = world
        .get_resource::<GpuDevice>()
        .map(|g| g.supports_multi_draw_indirect())
        .unwrap_or(false);
    if !supports_indirect {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // Require the full GPU resource set + the populated draw list. Absent any of
    // them there is nothing to route; stay on the legacy path.
    let has_all = world.get_resource::<GpuDevice>().is_some()
        && world.get_resource::<BufferStore>().is_some()
        && world.get_resource::<TextureStore>().is_some()
        && world.get_resource::<MeshGpuStore>().is_some()
        && world.get_resource::<MaterialStore>().is_some()
        && world.get_resource::<MaterialBindGroupStore>().is_some()
        && world.get_resource::<DefaultMaterialBindGroups>().is_some()
        && world.get_resource::<VisibilityBitset3D>().is_some()
        && world.get_resource::<DrawLists>().is_some();
    if !has_all {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // Gather ALL visible unlit opaque draws. `entity_indices[i]` is the
    // `DrawCommand::entity_index` of `inputs[i]`, so eligible inputs can be
    // mapped back to their commands in `draw_lists.unlit` after partitioning.
    let (inputs, entity_indices, any_unlit) = gather_live_unlit_draws(world);
    if !any_unlit || inputs.is_empty() {
        clear_gpu_driven_unlit_resources(world);
        return;
    }

    // Build the batches with the GPU stores checked out. `build_unlit_batches`
    // partitions `inputs` into eligible batches + an `ineligible` leftover list.
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let textures = world.remove_resource::<TextureStore>().unwrap();
    let white = world
        .get_resource::<DefaultMaterialBindGroups>()
        .map(|d| d.white_texture);
    let built = white
        .and_then(|white| textures.view(white).ok().cloned())
        .and_then(|white_view| {
            let pipeline = world.get_resource::<crate::unlit::UnlitPipelineRes>()?;
            let layout = pipeline.bindless_textures_bgl.as_ref()?;
            build_unlit_batches(&inputs, &gpu, &mut buffers, &textures, &white_view, layout)
        });
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(textures);

    // Nothing eligible (`None`): pure legacy, whole `draw_lists.unlit` intact.
    let Some(batches) = built else {
        clear_gpu_driven_unlit_resources(world);
        return;
    };

    // The eligible inputs are exactly those NOT reported in `ineligible`. Map
    // them to their commands' `entity_index` so we can (a) capture an eligible
    // command's group-3 material bind group as the GPU-driven draw's DUMMY (the
    // bindless path no longer reads group 3; it derives colour per-instance from
    // the group-3 `MaterialParams`) and (b) remove only the eligible commands
    // from the legacy list, leaving the ineligible leftovers for the legacy loop.
    let (ineligible_set, eligible_entity_indices) =
        build_eligible_entity_indices(&batches.ineligible, &entity_indices);

    // `entity_index -> bindless slot` for every eligible draw, reusing the same
    // `dedup_index` over `material_key` that `build_batch_resources` uses for the
    // slot assignment (iterated in the same caller order, skipping the
    // format-ineligible). The camera collect uses this to rewrite the generic
    // instance buffer's hash `material_id` to the slot the bindless fragment
    // indexes; without it the fragment samples an out-of-range params slot.
    let instance_slots = {
        let mut slot_keys = DedupIndex::with_capacity(inputs.len());
        let mut map = HashMap::with_capacity(eligible_entity_indices.len());
        for (i, input) in inputs.iter().enumerate() {
            if ineligible_set.contains(&i) {
                continue;
            }
            let (slot, _) = slot_keys.index(input.material_key);
            map.insert(entity_indices[i], slot);
        }
        map
    };

    // Capture a group-3 bind group from any ELIGIBLE command in
    // `draw_lists.unlit` to bind as the bindless pipeline's group-3 DUMMY. The
    // bindless fragment ignores group 3 (per-material params live on group 3),
    // so any eligible command's bind group is fine -- it need NOT be neutral. If
    // somehow none resolves, bail to pure legacy rather than leave the layout
    // slot unbound.
    let representative_material_bg = {
        let draw_lists = world.resource::<DrawLists>();
        representative_material_bind_group(&draw_lists.unlit, &eligible_entity_indices)
    };
    let Some(representative_material_bg) = representative_material_bg else {
        clear_gpu_driven_unlit_resources(world);
        return;
    };

    // Remove only the eligible commands from the legacy unlit list, leaving the
    // ineligible leftovers for the legacy loop to draw after the GPU-driven
    // batch. Matching on `entity_index` is safe: `collect_draw_lists` emits one
    // unlit command per visible entity and the producer gathers from the same
    // entity set, so the eligible entity indices identify exactly those commands.
    {
        let draw_lists = world.resource_mut::<DrawLists>();
        draw_lists
            .unlit
            .retain(|cmd| !eligible_entity_indices.contains(&cmd.entity_index));
    }

    let state = UnlitGpuDrivenState {
        cull: batches.cull,
        max_instances: batches.required_cull_capacity().max(64),
        representative_material_bg,
    };
    world.insert_resource(batches.gpu_driven_draw);
    world.insert_resource(batches.multi_batch_args);
    world.insert_resource(batches.bindless_textures);
    world.insert_resource(BindlessDraw { enabled: true });
    // The cull reads the CPU `InstanceBuffer`; route it to the per-batch records.
    world.insert_resource(batches.instances);
    world.insert_resource(BindlessInstanceSlots(instance_slots));
    world.insert_resource(state);
}

/// Remove every resource the GPU-driven unlit path publishes, returning the
/// world to the pure-legacy unlit configuration. Called whenever routing is
/// disabled or falls back, so a frame that does not route is byte-identical to
/// the legacy pipeline (and the next frame re-decides cleanly).
fn clear_gpu_driven_unlit_resources(world: &mut World) {
    world.remove_resource::<UnlitGpuDrivenState>();
    world.remove_resource::<GpuDrivenDraw>();
    world.remove_resource::<MultiBatchArgs>();
    world.remove_resource::<BindlessTextures>();
    world.remove_resource::<BindlessDraw>();
    world.remove_resource::<BindlessInstanceSlots>();
}

/// Walk the visible non-transparent unlit draws and turn the GPU-driven
/// *eligible* ones into [`UnlitBatchInput`]s. Returns
/// `(inputs, entity_indices, any_unlit)`:
///   * `inputs` holds one entry per eligible visible unlit draw;
///   * `entity_indices[i]` is the `DrawCommand::entity_index` of `inputs[i]`
///     (so the caller can map an eligible input back to its command in
///     `draw_lists.unlit` and remove just that command, leaving ineligible
///     leftovers for the legacy loop);
///   * `any_unlit` is true if at least one visible non-transparent unlit draw
///     exists.
///
/// Considered draws are opaque OR alpha-cutoff unlit (both render on the
/// GPU-driven pipeline; see [`is_gpu_driven_alpha_mode`]). Blend draws are not
/// considered here -- they go through the transparent pass. Ineligible
/// considered draws (vertex-overridden, unloaded albedo, authored non-default
/// sampling, or a non-`PositionNormalUv` mesh) are simply not pushed; they keep
/// their command in `draw_lists.unlit` and render via the legacy loop, so
/// eligible (GPU-driven) and ineligible (legacy) unlit draws coexist this
/// frame.
/// Per-material colour / tiling / offset / cutoff are captured into
/// [`UnlitBatchInput::params`] and reproduced exactly by the bindless fragment,
/// so they no longer gate eligibility.
fn gather_live_unlit_draws(world: &World) -> (Vec<UnlitBatchInput>, Vec<u32>, bool) {
    let visibility = world.resource::<VisibilityBitset3D>();
    let material_store = world.resource::<MaterialStore>();
    let mesh_gpu_store = world.resource::<MeshGpuStore>();
    let material_bind_groups = world.resource::<MaterialBindGroupStore>();
    let vertex_overrides = world.get_resource::<MeshVertexOverrideStore>();

    let mut inputs: Vec<UnlitBatchInput> = Vec::new();
    let mut entity_indices: Vec<u32> = Vec::new();
    let mut any_unlit = false;

    let entities: Vec<_> = world.all_entities().collect();
    for entity in entities {
        let Some(renderer) = world.get_component::<MeshRenderer3D>(entity) else {
            continue;
        };
        if !renderer.enabled || !visibility.test(entity.index()) {
            continue;
        }
        let Some(material) = material_store.material(renderer.material) else {
            continue;
        };
        // Only unlit draws participate in the unlit routing.
        if material.pipeline_kind() != MaterialPipelineKind::Unlit {
            continue;
        }
        // Opaque + cutoff route through this (forward) unlit pass; blend goes to
        // the transparent pass and is never GPU-driven here.
        let Some(unlit) = material.as_any().downcast_ref::<UnlitMaterial>() else {
            continue;
        };
        if !is_gpu_driven_alpha_mode(unlit) {
            continue;
        }
        any_unlit = true;

        let eligible = || -> Option<UnlitBatchInput> {
            if !is_bindless_material_compatible(unlit) {
                return None;
            }
            let transform = world.get_component::<GlobalTransform3D>(entity)?;
            let mesh_filter = world.get_component::<MeshFilter3D>(entity)?;
            // Skinned entities draw with a per-entity vertex override; never
            // batch them.
            if world
                .get_component::<acacia_render3d::SkinnedMeshRenderer3D>(entity)
                .is_some()
            {
                return None;
            }
            if vertex_overrides
                .as_deref()
                .and_then(|overrides| overrides.get(entity))
                .is_some()
            {
                return None;
            }
            // Resolve the albedo texture. A textured material must be fully
            // uploaded (matching the legacy `has_texture = texture_ready` gate);
            // if its handle is set but not yet ready, it is ineligible this
            // frame (stays on the legacy path). A no-texture material is
            // eligible with `has_texture = 0` and no registered slot texture.
            let (albedo_texture, has_texture) = match unlit.albedo_texture.as_ref() {
                Some(albedo) => {
                    let texture = material_bind_groups.cached_base_texture(albedo)?;
                    (Some(texture), 1u32)
                }
                None => (None, 0u32),
            };

            let level = world
                .get_component::<LodIndex>(entity)
                .map(|l| l.0)
                .unwrap_or(0);
            let gpu_mesh = cached_lod_gpu_mesh(&mesh_filter, level, &mesh_gpu_store)?;
            if gpu_mesh.vertex_format != VertexFormat::PositionNormalUv {
                return None;
            }
            let mesh = mesh_filter.mesh.get()?;
            let (center, radius) = bounding_sphere(&mesh.bounds, &transform);
            let model = Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation,
                transform.position,
            );
            // Per-material params mirroring exactly what the legacy group-3
            // uniform would carry: `alpha_cutoff` from the alpha mode (0.0 for
            // opaque), `has_texture` from actual upload readiness above.
            let alpha_cutoff = match unlit.alpha_mode {
                AlphaMode::Cutoff(c) => c,
                _ => 0.0,
            };
            let params = MaterialParams {
                base_color: unlit.base_color,
                tiling: unlit.tiling,
                offset: unlit.offset,
                alpha_cutoff,
                has_texture,
                // Unlit has no specular response; the unlit fragment never reads
                // `shininess`. Carry the neutral default so the shared struct is
                // fully initialised.
                shininess: 32.0,
                _pad: 0.0,
            };
            Some(UnlitBatchInput {
                mesh_key: stable_key(mesh_filter.lod_mesh(level).id().uuid().as_bytes()),
                gpu_mesh,
                bounds_center: center.to_array(),
                bounds_radius: radius,
                model_matrix: model.to_cols_array_2d(),
                material_key: stable_key(renderer.material.0.uuid().as_bytes()),
                albedo_texture,
                params,
            })
        }();

        // Eligible draws are batched (and removed from the legacy list later);
        // ineligible ones stay in `draw_lists.unlit` untouched for the legacy
        // loop. Either way the entity is a visible non-transparent unlit draw.
        if let Some(input) = eligible {
            inputs.push(input);
            entity_indices.push(entity.index());
        }
    }

    (inputs, entity_indices, any_unlit)
}
