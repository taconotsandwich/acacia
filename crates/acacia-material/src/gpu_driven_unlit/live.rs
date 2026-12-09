use super::*;
use acacia_ecs::{Active, Entity};

#[cfg(test)]
#[path = "../tests/gpu_driven_unlit/live/mod.rs"]
pub(super) mod tests;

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
pub struct UnlitGpuCullFeature {
    /// The copies the cull parameters stream through, kept across the frames
    /// that each configure a cull of their own.
    params: acacia_gpu::StreamedBuffer,
}

impl Default for UnlitGpuCullFeature {
    fn default() -> Self {
        Self {
            params: GpuCullFeature::default().params,
        }
    }
}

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
        build_gpu_cull_feature(state.max_instances, state.cull, &self.params, graph, world);
    }
}

pub(crate) fn build_gpu_cull_feature(
    max_instances: u32,
    cull: MultiBatchCull,
    params: &acacia_gpu::StreamedBuffer,
    graph: &mut RenderGraph,
    world: &World,
) {
    GpuCullFeature {
        max_instances,
        hiz_enabled: false,
        multi_batch: Some(cull),
        two_phase: None,
        params: params.clone(),
    }
    .build(graph, world);
}

pub(crate) fn has_live_gpu_driven_resources(world: &World) -> bool {
    let supports_indirect = world
        .get_resource::<GpuDevice>()
        .is_some_and(|g| g.supports_multi_draw_indirect());
    supports_indirect
        && world.get_resource::<BufferStore>().is_some()
        && world.get_resource::<TextureStore>().is_some()
        && world.get_resource::<MeshGpuStore>().is_some()
        && world.get_resource::<MaterialStore>().is_some()
        && world.get_resource::<MaterialBindGroupStore>().is_some()
        && world.get_resource::<DefaultMaterialBindGroups>().is_some()
        && world.get_resource::<VisibilityBitset3D>().is_some()
        && world.get_resource::<DrawLists>().is_some()
}

pub(crate) struct ResolvedBatchMaterial<'a> {
    pub compatible: bool,
    pub albedo_texture: Option<&'a acacia_loader::Handle<acacia_image::Texture>>,
    pub alpha_mode: AlphaMode,
    pub base_color: [f32; 4],
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub shininess: f32,
}

pub(crate) fn gather_live_material_draws<M: crate::material::Material>(
    world: &World,
    kind: MaterialPipelineKind,
    check_overrides: bool,
    skip_crossfade: bool,
    resolve_material: impl Fn(&M) -> Option<ResolvedBatchMaterial<'_>>,
) -> (Vec<UnlitBatchInput>, Vec<u32>, bool) {
    let visibility = world.resource::<VisibilityBitset3D>();
    let material_store = world.resource::<MaterialStore>();
    let mesh_gpu_store = world.resource::<MeshGpuStore>();
    let material_bind_groups = world.resource::<MaterialBindGroupStore>();
    let vertex_overrides = check_overrides
        .then(|| world.get_resource::<MeshVertexOverrideStore>())
        .flatten();
    let model_history = world.get_resource::<crate::draw::ModelBindGroupStore>();

    let mut draws: Vec<(u32, UnlitBatchInput)> = Vec::new();
    let mut any_matching = false;
    world.query_each::<(
        Entity,
        &MeshRenderer3D,
        &MeshFilter3D,
        &GlobalTransform3D,
        Option<&acacia_render3d::SkinnedMeshRenderer3D>,
        Option<&LodIndex>,
        Option<&LodCrossfade>,
    ), Active, ()>(|(entity, renderer, mesh_filter, transform, skinned, lod, crossfade)| {
        if !visibility.test(entity.index()) {
            return;
        }
        let Some(material) = material_store.material(renderer.material) else {
            return;
        };
        if material.pipeline_kind() != kind {
            return;
        }
        let Some(typed) = material.as_any().downcast_ref::<M>() else {
            return;
        };
        let Some(spec) = resolve_material(typed) else {
            return;
        };
        any_matching = true;

        let eligible = || -> Option<UnlitBatchInput> {
            if !spec.compatible || skinned.is_some() {
                return None;
            }
            if skip_crossfade && crossfade.is_some_and(|fade| fade.0 != 0.0) {
                return None;
            }
            if vertex_overrides
                .as_deref()
                .and_then(|overrides| overrides.get(entity))
                .is_some()
            {
                return None;
            }
            let (albedo_texture, has_texture) = match spec.albedo_texture {
                Some(albedo) => (Some(material_bind_groups.cached_base_texture(albedo)?), 1u32),
                None => (None, 0u32),
            };
            let level = lod.map(|l| l.0).unwrap_or(0);
            let gpu_mesh = cached_lod_gpu_mesh(mesh_filter, level, &mesh_gpu_store)?;
            if gpu_mesh.vertex_format != MeshVertexAttributes::PositionNormalUv {
                return None;
            }
            let mesh = mesh_filter.mesh.get()?;
            let (center, radius) = bounding_sphere(&mesh.bounds, transform);
            let model = Mat4::from_scale_rotation_translation(transform.scale, transform.rotation, transform.position);
            let alpha_cutoff = match spec.alpha_mode {
                AlphaMode::Cutoff(c) => c,
                _ => 0.0,
            };
            let params = MaterialParams {
                base_color: spec.base_color,
                tiling: spec.tiling,
                offset: spec.offset,
                alpha_cutoff,
                has_texture,
                shininess: spec.shininess,
                _pad: 0.0,
            };
            Some(UnlitBatchInput {
                mesh_key: stable_key(mesh_filter.lod_mesh(level).id().uuid().as_bytes()),
                gpu_mesh,
                bounds_center: center.to_array(),
                bounds_radius: radius,
                model_matrix: model.to_cols_array_2d(),
                previous_model_matrix: model_history
                    .as_deref()
                    .map_or(model, |history| history.previous_model_matrix(entity, model))
                    .to_cols_array_2d(),
                material_key: stable_key(renderer.material.0.uuid().as_bytes()),
                albedo_texture,
                params,
            })
        }();

        if let Some(input) = eligible {
            draws.push((entity.index(), input));
        }
    });

    draws.sort_by_key(|(index, _)| *index);
    let (entity_indices, inputs) = draws.into_iter().unzip();
    (inputs, entity_indices, any_matching)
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
    matches!(material.alpha_mode, AlphaMode::Opaque | AlphaMode::Cutoff(_))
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
///   * a GPU resource or bindless pipeline needed to build the batches is unavailable.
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
    if !has_live_gpu_driven_resources(world) {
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

    // Map eligible inputs back to the commands replaced by the bindless batches.
    let (ineligible_set, eligible_entity_indices) = build_eligible_entity_indices(&batches.ineligible, &entity_indices);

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

    // Remove only the eligible commands from the legacy unlit list, leaving the
    // ineligible leftovers for the legacy loop to draw after the GPU-driven
    // batch. Matching on `entity_index` is safe: `collect_draw_lists` emits one
    // unlit command per visible entity and the producer gathers from the same
    // entity set, so the eligible entity indices identify exactly those commands.
    {
        let draw_lists = world.resource_mut::<DrawLists>();
        draw_lists
            .unlit
            .retain(|cmd| cmd.instances.is_some() || !eligible_entity_indices.contains(&cmd.entity_index));
    }

    let state = UnlitGpuDrivenState {
        cull: batches.cull,
        max_instances: batches.required_cull_capacity().max(64),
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
    gather_live_material_draws::<UnlitMaterial>(world, MaterialPipelineKind::Unlit, true, false, |unlit| {
        if !is_gpu_driven_alpha_mode(unlit) {
            return None;
        }
        Some(ResolvedBatchMaterial {
            compatible: is_bindless_material_compatible(unlit),
            albedo_texture: unlit.albedo_texture.as_ref(),
            alpha_mode: unlit.alpha_mode,
            base_color: [
                unlit.base_color.r,
                unlit.base_color.g,
                unlit.base_color.b,
                unlit.base_color.a,
            ],
            tiling: unlit.tiling,
            offset: unlit.offset,
            shininess: 32.0,
        })
    })
}
