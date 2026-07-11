//! Production lit batch builder + live wiring for the GPU-driven LIT
//! (Blinn-Phong) forward pass (slice 5).
//!
//! This mirrors [`crate::gpu_driven_unlit`] for the lit pipeline. The unlit
//! slice (1-4) proved out the GPU-driven batch path (multi-batch cull +
//! `multi_draw_indexed_indirect` + bindless per-material params); this module
//! extends it to lit draws, reusing the shared, material-kind-agnostic batch
//! builder [`crate::gpu_driven_unlit::build_batch_resources`] (geometry
//! concatenation, the bindless registry, per-instance records, the per-batch
//! indirect-args, and the cull parameters are identical -- only the gather step
//! and the fragment shader differ).
//!
//! Two layers:
//!
//! * [`build_lit_batches`] -- a thin wrapper over `build_batch_resources` that
//!   packages the result into a [`LitGpuDrivenDraw`] gate (distinct from the
//!   unlit [`GpuDrivenDraw`] so the unlit draw branch NEVER fires on lit data).
//! * [`build_gpu_driven_lit_batches`] + [`LitGpuCullFeature`] -- the live wiring:
//!   a PreRender producer gathers the frame's visible lit opaque/cutoff draws,
//!   builds the batches (gated default-on via [`GpuDrivenLitConfig`]), publishes
//!   the resources, and removes only the eligible commands from `draw_lists.lit`
//!   so ineligible leftovers stay on the legacy lit loop; the feature schedules
//!   the frustum-only cull when those resources exist.
//!
//! # Scope (this slice)
//!
//! * **NON-Forward+ only.** When the Forward+ lighting feature is active for a
//!   frame the producer falls back to the pure legacy lit path (BINDLESS is
//!   never combined with FORWARD_PLUS here). Detected by inspecting the
//!   [`RenderPipeline`]'s features.
//! * **Mutually exclusive with the GPU-driven unlit path per frame.** The unlit
//!   and lit GPU-driven paths both flow through ONE [`GpuCullFeature`] and its
//!   shared `instance_data` / `visible_instances` / `indirect_args` graph buffers
//!   + the CPU [`InstanceBuffer`]; two cull features producing those names would
//!   collide. So this producer runs AFTER `build_gpu_driven_unlit_batches` and,
//!   if that published an [`UnlitGpuDrivenState`] this frame, stays fully legacy.
//!   The two cull features ([`UnlitGpuCullFeature`] /
//!   [`LitGpuCullFeature`]) thus never both fire, and lit GPU-driven only
//!   activates on frames with no GPU-driven unlit draws.
//!
//! Eligibility per draw: an opaque OR cutoff [`LitMaterial`] (blend goes to the
//! transparent pass), a `PositionNormalUv` mesh (enforced in the shared
//! builder), a fully-uploaded asset albedo (or no texture, `has_texture = 0`),
//! no runtime texture, no per-entity vertex override (skinned draws excluded),
//! and the adapter must advertise the bindless features (the lit GPU-driven path
//! is bindless-only -- per-material `base_color` / `shininess` / tiling / offset
//! / cutoff can only be reproduced byte-identically via the group-6
//! `MaterialParams`).

use acacia_ecs::{GlobalTransform3D, Resource, World};
use acacia_gpu::{BindGroupHandle, BufferStore, GpuDevice, TextureStore};
use acacia_mesh::VertexFormat;
use acacia_render::components::{MeshFilter, MeshRenderer};
use acacia_render::feature::RenderFeature;
use acacia_render::gpu_cull::{GpuCullFeature, MultiBatchCull};
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::lod::LodIndex;
use acacia_render::visibility::{bounding_sphere, VisibilityBitset};
use acacia_render::{InstanceBuffer, MultiBatchArgs, RenderPipeline};
use glam::Mat4;

use crate::bindless::{BindlessTextures, MaterialParams};
use crate::draw::{DefaultMaterialBindGroups, DrawLists, MaterialBindGroupStore, MultiBatchDraw};
use crate::gpu_driven_unlit::{build_batch_resources, UnlitBatchInput, UnlitGpuDrivenState};
use crate::lit::LitMaterial;
use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind, MaterialStore};

/// Stable id of the Forward+ lighting feature. The producer checks the
/// [`RenderPipeline`] for an enabled feature with this id to decide whether the
/// frame is Forward+ (in which case the lit GPU-driven path stays legacy).
const FORWARD_PLUS_FEATURE_ID: &str = "acacia::forward_plus_lighting";

/// Production toggle for routing the live lit forward pass through the
/// GPU-driven batch path. The lit sibling of [`crate::GpuDrivenUnlitConfig`].
/// Defaults to **on**: when present-and-enabled (or absent, treated as default
/// off by the producer's explicit gate) the lit batch builder runs for eligible
/// non-Forward+ draws; when disabled, the legacy per-entity lit loop runs
/// unchanged.
#[derive(Clone, Copy, Debug)]
pub struct GpuDrivenLitConfig {
    /// Whether eligible lit opaque/cutoff draws route through the GPU-driven
    /// batch path. `true` by default.
    pub enabled: bool,
}

impl Default for GpuDrivenLitConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl Resource for GpuDrivenLitConfig {}

/// Opt-in gate for the GPU-driven LIT draw, carrying the unified vertex/index
/// buffers + batch count. The lit analogue of [`crate::draw::GpuDrivenDraw`],
/// deliberately a DISTINCT type so the unlit draw branch (which keys off
/// `GpuDrivenDraw`) never fires on lit batch data, even though both share the
/// cull buffers. Present only when [`build_gpu_driven_lit_batches`] routed lit
/// draws this frame; absent => the lit sub-pass runs the legacy loop.
pub struct LitGpuDrivenDraw {
    pub enabled: bool,
    /// Unified geometry for the `multi_draw_indexed_indirect` over the batches.
    pub batches: Option<MultiBatchDraw>,
}

impl Resource for LitGpuDrivenDraw {}

/// Per-frame state published by [`build_gpu_driven_lit_batches`] when the live
/// lit forward pass is routed through the GPU-driven batch path this frame. The
/// lit analogue of [`UnlitGpuDrivenState`]; carries the multi-batch cull
/// parameters, the cull output capacity, and a representative group-3 lit
/// material bind group bound as a DUMMY (the bindless lit fragment derives every
/// per-material field from the group-6 `MaterialParams`, so any valid lit
/// material bind group satisfies the pipeline layout's group-3 slot).
///
/// Presence is the per-frame switch [`LitGpuCullFeature`] reads to schedule the
/// cull, and the signal the `OpaqueUnlitFeature` lit sub-pass reads to take its
/// GPU-driven branch. Absent (the default, and whenever routing falls back to
/// legacy or the unlit path took the cull this frame) the cull feature adds
/// nothing and the lit sub-pass runs the legacy loop, so the graph is
/// byte-for-byte the legacy graph.
#[derive(Clone, Copy, Debug)]
pub struct LitGpuDrivenState {
    /// Per-batch cull parameters (`batch_count`, `max_per_batch`).
    pub cull: MultiBatchCull,
    /// `GpuCullFeature::max_instances` sized so every batch's `visible_indices`
    /// segment fits (floored at 64 like the unlit path).
    pub max_instances: u32,
    /// A group-3 lit material bind group bound on the GPU-driven draw purely as a
    /// DUMMY to satisfy the bindless lit pipeline layout (which still lists the
    /// group-3 material layout for binding-index stability). The bindless lit
    /// fragment does NOT read group 3 -- it derives base_color / tiling / offset
    /// / alpha_cutoff / shininess / has_texture per-instance from the group-6
    /// `MaterialParams` -- so any valid lit material bind group works here.
    pub representative_material_bg: BindGroupHandle,
}

impl Resource for LitGpuDrivenState {}

/// The GPU-driven lit batch resources produced from a set of eligible lit draws.
pub struct LitBatches {
    /// Opt-in gate carrying the unified vertex/index buffers + batch count.
    pub gpu_driven_draw: LitGpuDrivenDraw,
    /// Per-batch indirect-args template (`instance_count` zeroed by the cull).
    pub multi_batch_args: MultiBatchArgs,
    /// Per-instance records (`mesh_id = batch index`, `material_id = bindless
    /// slot`), in batch-builder push order.
    pub instances: InstanceBuffer,
    /// Bindless albedo + per-material params registry (built against a white
    /// fallback), bound at group 6 on the lit bindless pipeline.
    pub bindless_textures: BindlessTextures,
    /// Cull configuration for the frustum-only `GpuCullFeature`.
    pub cull: MultiBatchCull,
    /// Number of distinct `(mesh, material)` batches.
    pub batch_count: u32,
    /// Indices (into the caller's input list) of draws that were NOT eligible
    /// for the GPU-driven path and must stay in the legacy lit list.
    pub ineligible: Vec<usize>,
}

impl LitBatches {
    /// The minimum `GpuCullFeature::max_instances` so every batch's
    /// `visible_indices` segment fits. Equals `batch_count * max_per_batch`.
    pub fn required_cull_capacity(&self) -> u32 {
        self.cull
            .batch_count
            .saturating_mul(self.cull.max_per_batch)
            .max(1)
    }
}

/// Build the GPU-driven lit batch resources from `inputs`.
///
/// Delegates the geometry concatenation + bindless registry + per-batch
/// indirect-args + cull parameters to the shared
/// [`build_batch_resources`], then packages the result into a
/// [`LitGpuDrivenDraw`]. Returns `None` when no input is eligible (the caller
/// then runs the pure legacy lit path). `fallback_view` fills every unregistered
/// bindless slot (typically a 1x1 white texture's view).
pub fn build_lit_batches(
    inputs: &[UnlitBatchInput],
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    textures: &TextureStore,
    fallback_view: &wgpu::TextureView,
) -> Option<LitBatches> {
    let res = build_batch_resources(inputs, gpu, buffers, textures, fallback_view)?;
    Some(LitBatches {
        gpu_driven_draw: LitGpuDrivenDraw {
            enabled: true,
            batches: Some(MultiBatchDraw {
                vertex_buffer: res.unified_vertex,
                index_buffer: res.unified_index,
                batch_count: res.batch_count,
            }),
        },
        multi_batch_args: MultiBatchArgs { args: res.args },
        instances: res.instances,
        bindless_textures: res.bindless_textures,
        cull: res.cull,
        batch_count: res.batch_count,
        ineligible: res.ineligible,
    })
}

/// Frustum-only multi-batch GPU cull for the live LIT forward pass.
///
/// The lit sibling of [`crate::gpu_driven_unlit::UnlitGpuCullFeature`]. When
/// [`LitGpuDrivenState`] is present this frame it delegates to a frustum-only
/// [`GpuCullFeature`] configured from it (producing `instance_data` /
/// `visible_instances` / `indirect_args` for the lit GPU-driven draw branch).
/// When the resource is absent it adds nothing. Because the producer guarantees
/// `LitGpuDrivenState` and `UnlitGpuDrivenState` are never both present in one
/// frame, this and `UnlitGpuCullFeature` never both build the (identically
/// named) cull buffers, so there is no render-graph resource collision.
pub struct LitGpuCullFeature;

impl RenderFeature for LitGpuCullFeature {
    fn id(&self) -> &'static str {
        "acacia::lit_gpu_cull"
    }

    fn name(&self) -> &str {
        "Lit GPU Cull"
    }

    fn description(&self) -> &str {
        "Frustum-only multi-batch GPU cull feeding the GPU-driven lit forward pass"
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some(state) = world.get_resource::<LitGpuDrivenState>() else {
            // No GPU-driven lit batches this frame: add nothing.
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

/// Collapse a 16-byte UUID into a stable 64-bit batch/material key.
fn stable_key(bytes: &[u8; 16]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// True when this lit material's alpha mode renders on a GPU-driven-compatible
/// pipeline. The GPU-driven lit (bindless) pipeline is built with
/// `depth_write_enabled: true` and `blend: None` -- exactly the legacy
/// `opaque_pipeline` / `cutoff_pipeline` states. So **opaque and cutoff** lit
/// draws are raster-equivalent on the GPU-driven path and are eligible. **Blend**
/// needs the alpha-blending pipeline + the depth-sorted transparent pass, so it
/// stays on the legacy (transparent) path.
fn is_gpu_driven_alpha_mode(material: &LitMaterial) -> bool {
    matches!(
        material.alpha_mode,
        AlphaMode::Opaque | AlphaMode::Cutoff(_)
    )
}

/// True when the bindless params and texture array reproduce this material.
/// Live runtime textures are bound only by the legacy material path and are not
/// represented in the bindless registry.
fn is_bindless_material_compatible(material: &LitMaterial) -> bool {
    material.albedo_runtime_texture.is_none()
}

/// True when the [`RenderPipeline`] has the Forward+ lighting feature enabled.
/// On such frames the lit GPU-driven path stays legacy (this slice does not
/// combine BINDLESS with FORWARD_PLUS).
fn forward_plus_active(world: &World) -> bool {
    world
        .get_resource::<RenderPipeline>()
        .map(|pipeline| {
            pipeline
                .feature_info()
                .iter()
                .any(|f| f.id == FORWARD_PLUS_FEATURE_ID && f.enabled)
        })
        .unwrap_or(false)
}

/// Read-only LOD-aware lookup of the GPU mesh `collect_draw_lists` uploaded for
/// this entity this frame (LOD slot, then primary fallback), without mutating.
fn cached_lod_gpu_mesh(
    mesh_filter: &MeshFilter,
    level: u8,
    mesh_gpu_store: &acacia_render::MeshGpuStore,
) -> Option<GpuMesh> {
    let selected = mesh_filter.lod_mesh(level);
    if let Some(mesh) = mesh_gpu_store.get(selected.id()) {
        return Some(mesh.clone());
    }
    mesh_gpu_store.get(mesh_filter.mesh.id()).cloned()
}

/// PreRender (exclusive) producer for the live GPU-driven LIT forward pass.
///
/// Mirrors [`crate::gpu_driven_unlit::build_gpu_driven_unlit_batches`]. When
/// [`GpuDrivenLitConfig`] is enabled, the frame is NOT Forward+, and the GPU-driven
/// UNLIT path did NOT claim the cull this frame, this gathers the frame's
/// *visible lit opaque/cutoff* draws, builds the batches via
/// [`build_lit_batches`], and -- when at least one draw is eligible -- publishes
/// the GPU-driven lit resources ([`LitGpuDrivenDraw`], [`MultiBatchArgs`],
/// [`BindlessTextures`], the per-batch [`InstanceBuffer`], and
/// [`LitGpuDrivenState`]). It then removes only the eligible commands from
/// `draw_lists.lit`, leaving the ineligible leftovers for the legacy lit loop.
///
/// Falls back to the **pure legacy** lit path (clearing any stale GPU-driven lit
/// resources and leaving `draw_lists.lit` intact) whenever:
///   * the config is absent or disabled, or
///   * the frame is Forward+ (see [`forward_plus_active`]), or
///   * the GPU-driven unlit path already published [`UnlitGpuDrivenState`] this
///     frame (mutual exclusion over the shared cull buffers), or
///   * the adapter lacks the bindless features (the lit GPU-driven pipeline is
///     `None`), or
///   * there are no visible non-transparent lit draws, or
///   * none of them is eligible, or
///   * a GPU resource needed to build the batches is unavailable, or
///   * a group-3 dummy lit material bind group cannot be resolved.
///
/// Runs after `collect_draw_lists` / `extract_instance_buffer` /
/// `prepare_instance_buffer` AND after `build_gpu_driven_unlit_batches`. Like the
/// unlit producer it overwrites the CPU [`InstanceBuffer`] with the per-batch
/// records the cull consumes; the GPU `InstanceGpuBuffer` other passes bind was
/// already uploaded earlier in PreRender, so PBR/unlit/stylized draws -- and the
/// lit leftovers -- are unaffected.
pub fn build_gpu_driven_lit_batches(world: &mut World) {
    let enabled = world
        .get_resource::<GpuDrivenLitConfig>()
        .map(|c| c.enabled)
        .unwrap_or(false);
    if !enabled {
        clear_gpu_driven_lit_resources(world);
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
        clear_gpu_driven_lit_resources(world);
        return;
    }

    // Forward+ frames stay fully legacy (no BINDLESS+FORWARD_PLUS this slice).
    if forward_plus_active(world) {
        clear_gpu_driven_lit_resources(world);
        return;
    }

    // Mutual exclusion: if the unlit GPU-driven path claimed the shared cull
    // buffers this frame, the lit path must not also drive a cull (the two
    // `GpuCullFeature`s would produce the same graph buffer names). Stay legacy.
    if world.get_resource::<UnlitGpuDrivenState>().is_some() {
        clear_gpu_driven_lit_resources(world);
        return;
    }

    // Require the full GPU resource set + the populated draw list, plus a lit
    // pipeline whose bindless variant compiled (the lit GPU-driven path is
    // bindless-only). Absent any of them, stay on the legacy path.
    let has_bindless_pipeline = world
        .get_resource::<crate::lit::LitPipelineRes>()
        .map(|p| p.bindless_pipeline.is_some())
        .unwrap_or(false);
    let has_all = has_bindless_pipeline
        && world.get_resource::<GpuDevice>().is_some()
        && world.get_resource::<BufferStore>().is_some()
        && world.get_resource::<TextureStore>().is_some()
        && world
            .get_resource::<acacia_render::MeshGpuStore>()
            .is_some()
        && world.get_resource::<MaterialStore>().is_some()
        && world.get_resource::<MaterialBindGroupStore>().is_some()
        && world.get_resource::<DefaultMaterialBindGroups>().is_some()
        && world.get_resource::<VisibilityBitset>().is_some()
        && world.get_resource::<DrawLists>().is_some();
    if !has_all {
        clear_gpu_driven_lit_resources(world);
        return;
    }

    // Gather ALL visible lit opaque/cutoff draws. `entity_indices[i]` is the
    // `DrawCommand::entity_index` of `inputs[i]`.
    let (inputs, entity_indices, any_lit) = gather_live_lit_draws(world);
    if !any_lit || inputs.is_empty() {
        clear_gpu_driven_lit_resources(world);
        return;
    }

    // Build the batches with the GPU stores checked out.
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let textures = world.remove_resource::<TextureStore>().unwrap();
    let white = world
        .get_resource::<DefaultMaterialBindGroups>()
        .map(|d| d.white_texture);
    let built = white
        .and_then(|white| textures.view(white).ok().cloned())
        .and_then(|white_view| {
            build_lit_batches(&inputs, &gpu, &mut buffers, &textures, &white_view)
        });
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(textures);

    // Nothing eligible (`None`): pure legacy, whole `draw_lists.lit` intact.
    let Some(batches) = built else {
        clear_gpu_driven_lit_resources(world);
        return;
    };

    // Map eligible inputs back to their commands' `entity_index`.
    let ineligible_set: std::collections::HashSet<usize> =
        batches.ineligible.iter().copied().collect();
    let eligible_entity_indices: std::collections::HashSet<u32> = entity_indices
        .iter()
        .enumerate()
        .filter(|(i, _)| !ineligible_set.contains(i))
        .map(|(_, &entity_index)| entity_index)
        .collect();

    // Capture a group-3 lit bind group from any ELIGIBLE command as the bindless
    // pipeline's group-3 DUMMY (the bindless lit fragment ignores group 3; the
    // per-material params live on group 6). Bail to legacy if none resolves.
    let representative_material_bg = {
        let draw_lists = world.resource::<DrawLists>();
        draw_lists
            .lit
            .iter()
            .filter(|cmd| !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT))
            .filter(|cmd| eligible_entity_indices.contains(&cmd.entity_index))
            .find_map(|cmd| cmd.material_bind_group_for(MaterialPassMask::FORWARD))
    };
    let Some(representative_material_bg) = representative_material_bg else {
        clear_gpu_driven_lit_resources(world);
        return;
    };

    // Remove only the eligible commands from the legacy lit list, leaving the
    // ineligible leftovers for the legacy lit loop after the GPU-driven batch.
    {
        let draw_lists = world.resource_mut::<DrawLists>();
        draw_lists
            .lit
            .retain(|cmd| !eligible_entity_indices.contains(&cmd.entity_index));
    }

    let state = LitGpuDrivenState {
        cull: batches.cull,
        max_instances: batches.required_cull_capacity().max(64),
        representative_material_bg,
    };
    world.insert_resource(batches.gpu_driven_draw);
    world.insert_resource(batches.multi_batch_args);
    world.insert_resource(batches.bindless_textures);
    // The cull reads the CPU `InstanceBuffer`; route it to the per-batch records.
    world.insert_resource(batches.instances);
    world.insert_resource(state);
}

/// Remove every resource the GPU-driven lit path publishes, returning the world
/// to the pure-legacy lit configuration. Called whenever routing is disabled or
/// falls back, so a frame that does not route is byte-identical to legacy (and
/// the next frame re-decides cleanly).
///
/// Only removes the lit-specific gate/state ([`LitGpuDrivenDraw`],
/// [`LitGpuDrivenState`]). The shared [`MultiBatchArgs`] / [`BindlessTextures`] /
/// [`InstanceBuffer`] are NOT removed here: when the unlit path is active they
/// belong to it, and when neither path is active they are harmless (no cull
/// feature reads them, and the lit/unlit draw branches gate on their own state).
fn clear_gpu_driven_lit_resources(world: &mut World) {
    world.remove_resource::<LitGpuDrivenState>();
    world.remove_resource::<LitGpuDrivenDraw>();
}

/// Walk the visible non-transparent lit draws and turn the GPU-driven *eligible*
/// ones into [`UnlitBatchInput`]s (reused as the shared batch input -- it already
/// carries the per-material `MaterialParams`, including `shininess`). Returns
/// `(inputs, entity_indices, any_lit)`.
///
/// Considered draws are opaque OR alpha-cutoff lit. Blend draws go through the
/// transparent pass. Ineligible considered draws (skinned, runtime-textured,
/// unloaded albedo, or a non-`PositionNormalUv` mesh) are simply not pushed;
/// they keep their command in `draw_lists.lit` and render via the legacy lit
/// loop, so eligible (GPU-driven) and ineligible (legacy) lit draws coexist this
/// frame.
fn gather_live_lit_draws(world: &World) -> (Vec<UnlitBatchInput>, Vec<u32>, bool) {
    let visibility = world.resource::<VisibilityBitset>();
    let material_store = world.resource::<MaterialStore>();
    let mesh_gpu_store = world.resource::<acacia_render::MeshGpuStore>();
    let material_bind_groups = world.resource::<MaterialBindGroupStore>();

    let mut inputs: Vec<UnlitBatchInput> = Vec::new();
    let mut entity_indices: Vec<u32> = Vec::new();
    let mut any_lit = false;

    let entities: Vec<_> = world.all_entities().collect();
    for entity in entities {
        let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
            continue;
        };
        if !renderer.enabled || !visibility.test(entity.index()) {
            continue;
        }
        let Some(material) = material_store.material(renderer.material) else {
            continue;
        };
        // Only lit draws participate in the lit routing.
        if material.pipeline_kind() != MaterialPipelineKind::Lit {
            continue;
        }
        let Some(lit) = material.as_any().downcast_ref::<LitMaterial>() else {
            continue;
        };
        // Opaque + cutoff route through this (forward) lit pass; blend goes to
        // the transparent pass and is never GPU-driven here.
        if !is_gpu_driven_alpha_mode(lit) {
            continue;
        }
        any_lit = true;

        let eligible = || -> Option<UnlitBatchInput> {
            if !is_bindless_material_compatible(lit) {
                return None;
            }
            let transform = world.get_component::<GlobalTransform3D>(entity)?;
            let mesh_filter = world.get_component::<MeshFilter>(entity)?;
            // Skinned entities draw with a per-entity vertex override; never
            // batch them.
            if world
                .get_component::<acacia_render::components::SkinnedMeshRenderer>(entity)
                .is_some()
            {
                return None;
            }
            // Resolve the albedo texture. A textured material must be fully
            // uploaded (matching the legacy `has_texture = texture_ready` gate);
            // if its handle is set but not yet ready, it is ineligible this
            // frame. A no-texture material is eligible with `has_texture = 0`.
            let (albedo_texture, has_texture) = match lit.albedo_texture.as_ref() {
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
            let gpu_mesh = cached_lod_gpu_mesh(mesh_filter, level, mesh_gpu_store)?;
            if gpu_mesh.vertex_format != VertexFormat::PositionNormalUv {
                return None;
            }
            let mesh = mesh_filter.mesh.get()?;
            let (center, radius) = bounding_sphere(&mesh.bounds, transform);
            let model = Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.rotation,
                transform.position,
            );
            // Per-material params mirroring exactly what the legacy group-3
            // `LitMaterialUniforms` would carry, INCLUDING `shininess` (the
            // Blinn-Phong specular exponent the bindless lit fragment reads).
            let alpha_cutoff = match lit.alpha_mode {
                AlphaMode::Cutoff(c) => c,
                _ => 0.0,
            };
            let params = MaterialParams {
                base_color: lit.base_color,
                tiling: lit.tiling,
                offset: lit.offset,
                alpha_cutoff,
                has_texture,
                shininess: lit.shininess,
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

        if let Some(input) = eligible {
            inputs.push(input);
            entity_indices.push(entity.index());
        }
    }

    (inputs, entity_indices, any_lit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_lit_material_is_bindless_compatible() {
        assert!(is_bindless_material_compatible(&LitMaterial::default()));
    }

    #[test]
    fn runtime_texture_is_not_bindless_compatible() {
        let material = LitMaterial {
            albedo_runtime_texture: Some(
                acacia_gpu::Handle::<acacia_gpu::RuntimeTexture>::PLACEHOLDER,
            ),
            ..Default::default()
        };

        assert!(!is_bindless_material_compatible(&material));
    }

    #[test]
    fn lit_alpha_modes_opaque_and_cutoff_are_gpu_driven() {
        let opaque = LitMaterial::default();
        assert!(is_gpu_driven_alpha_mode(&opaque));
        let cutoff = LitMaterial {
            alpha_mode: AlphaMode::Cutoff(0.5),
            ..Default::default()
        };
        assert!(is_gpu_driven_alpha_mode(&cutoff));
        let blend = LitMaterial {
            alpha_mode: AlphaMode::Blend,
            ..Default::default()
        };
        assert!(!is_gpu_driven_alpha_mode(&blend));
    }

    #[test]
    fn config_defaults_on() {
        assert!(GpuDrivenLitConfig::default().enabled);
    }

    #[test]
    fn lit_cull_feature_adds_nothing_without_state() {
        let world = World::new();
        let mut graph = RenderGraph::new(64, 64);
        LitGpuCullFeature.build(&mut graph, &world);
        assert_eq!(graph.pass_count(), 0);
    }

    #[test]
    fn forward_plus_active_detects_enabled_feature() {
        use crate::forward_plus::ForwardPlusLightingFeature;

        // No pipeline => not Forward+.
        let mut world = World::new();
        assert!(!forward_plus_active(&world));

        // Pipeline without the Forward+ feature => not Forward+.
        world.insert_resource(RenderPipeline::new());
        assert!(!forward_plus_active(&world));

        // Pipeline WITH the Forward+ feature (enabled) => Forward+.
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(ForwardPlusLightingFeature::new()));
        world.insert_resource(pipeline);
        assert!(forward_plus_active(&world));
    }

    /// A dummy `LitGpuDrivenState` for the fallback tests (its fields are never
    /// dereferenced on the legacy fallback path).
    fn dummy_lit_state() -> LitGpuDrivenState {
        LitGpuDrivenState {
            cull: MultiBatchCull {
                batch_count: 1,
                max_per_batch: 1,
            },
            max_instances: 64,
            representative_material_bg: BindGroupHandle::PLACEHOLDER,
        }
    }

    #[test]
    fn producer_clears_state_when_config_disabled() {
        let mut world = World::new();
        world.insert_resource(GpuDrivenLitConfig { enabled: false });
        // A stale state from a prior frame must be cleared on a disabled frame.
        world.insert_resource(dummy_lit_state());
        world.insert_resource(LitGpuDrivenDraw {
            enabled: true,
            batches: None,
        });

        build_gpu_driven_lit_batches(&mut world);

        assert!(world.get_resource::<LitGpuDrivenState>().is_none());
        assert!(world.get_resource::<LitGpuDrivenDraw>().is_none());
    }

    #[test]
    fn producer_yields_to_unlit_gpu_driven_path() {
        use acacia_render::gpu_cull::MultiBatchCull as Cull;

        let mut world = World::new();
        world.insert_resource(GpuDrivenLitConfig { enabled: true });
        // The unlit GPU-driven path claimed the shared cull this frame.
        world.insert_resource(UnlitGpuDrivenState {
            cull: Cull {
                batch_count: 1,
                max_per_batch: 1,
            },
            max_instances: 64,
            representative_material_bg: BindGroupHandle::PLACEHOLDER,
        });
        // Any stale lit state must be cleared (lit yields to unlit this frame).
        world.insert_resource(dummy_lit_state());

        build_gpu_driven_lit_batches(&mut world);

        assert!(
            world.get_resource::<LitGpuDrivenState>().is_none(),
            "lit must yield (clear its state) when the unlit GPU-driven path is active"
        );
    }

    #[test]
    fn producer_clears_state_when_forward_plus_active() {
        use crate::forward_plus::ForwardPlusLightingFeature;

        let mut world = World::new();
        world.insert_resource(GpuDrivenLitConfig { enabled: true });
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(ForwardPlusLightingFeature::new()));
        world.insert_resource(pipeline);
        world.insert_resource(dummy_lit_state());

        build_gpu_driven_lit_batches(&mut world);

        assert!(
            world.get_resource::<LitGpuDrivenState>().is_none(),
            "lit GPU-driven must fall back to legacy on Forward+ frames"
        );
    }
}
