use acacia_ecs::{GlobalTransform3D, Resource, World};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::camera::{Camera3D, Frustum};
use crate::feature::{PipelineSlot, RenderFeature};
use crate::graph::RenderGraph;
use crate::indirect::DrawIndexedIndirectArgs;
use crate::instance_buffer::InstanceBuffer;

/// Size of `DrawIndexedIndirectArgs` in bytes (5 x u32 = 20 bytes).
const DRAW_INDIRECT_ARGS_SIZE: u64 = 20;

/// Size of a single `InstanceData` struct in bytes.
const INSTANCE_DATA_STRIDE: u64 = 112;

/// GPU-side `CullParams` matching the WGSL struct in `shaders/cull/gpu_cull.wgsl`.
/// std140 layout: 6 `vec4<f32>` planes (96) + `mat4x4<f32>` (64) +
/// `vec2<f32>` viewport (8) + 2 `u32` scalars (8) = 176 bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CullParamsGpu {
    frustum_planes: [[f32; 4]; 6],
    view_proj: [f32; 16],
    viewport_size: [f32; 2],
    instance_count: u32,
    hiz_mip_count: u32,
}

const _: () = assert!(std::mem::size_of::<CullParamsGpu>() == 176);

/// Resolve the active camera's frustum and view-projection matrix, mirroring
/// the priority-selection in `active_camera_projection` (ssao/volumetric).
/// Falls back to an identity view-projection when no camera is configured;
/// the frustum derived from identity admits everything inside clip space.
fn active_camera_frustum(world: &World) -> (Frustum, Mat4) {
    let mut selected: Option<(i32, Frustum, Mat4)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _, _)| *priority >= camera.priority)
        {
            return;
        }
        let view_proj = camera.projection_matrix() * camera.view_matrix(transform);
        selected = Some((camera.priority, camera.frustum(transform), view_proj));
    });

    selected
        .map(|(_, frustum, vp)| (frustum, vp))
        .unwrap_or_else(|| (Frustum::from_view_proj(Mat4::IDENTITY), Mat4::IDENTITY))
}

/// Build the cull shader by inlining its `#import`s. acacia-render does not
/// depend on the shader preprocessor crate, so a minimal resolver handles the
/// `#ifdef <NAME>` / `#else` / `#endif` / `#import` directives directly.
///
/// Two guard names are recognised: `HAS_HIZ` (the occlusion test) and
/// `MULTI_BATCH` (the per-batch indirect-args array for the multi-draw path).
/// A guard is "defined" when the matching argument is set; defined branches
/// keep their body (only the directive lines drop) and undefined branches drop
/// their body. `#else` flips the active branch. The directives never nest in
/// this shader, but the stack-based resolver handles nesting correctly anyway.
///
/// When `has_hiz` is true the `hiz_test.wgsl` helpers are inlined alongside
/// `instance.wgsl`; when false those imports and their guarded callers drop,
/// yielding the frustum-only variant.
///
/// `multi_batch` selects the `array<DrawIndexedIndirectArgs>` binding + the
/// per-batch routing in `cs_main`; the single-batch (`multi_batch = false`)
/// output is byte-identical to what the #4 path compiled, so existing callers
/// (and their tests) are unaffected.
fn cull_shader_source_with(has_hiz: bool, multi_batch: bool) -> String {
    cull_shader_source_guards(has_hiz, multi_batch, CullPhase::Single)
}

/// WGSL for the two-phase occlusion cull, phase 1 (entry point `cs_phase1`).
///
/// Compiled from the same `shaders/cull/gpu_cull.wgsl` source as the
/// single-phase path with the `TWO_PHASE` guard defined (which also forces the
/// HiZ helpers in). Bindings, in order: `params` (uniform 0), `instances`
/// (storage read 1), `visible_indices` (storage read_write 2),
/// `rejected_indices` (storage read_write 3), `hiz_pyramid` (storage read 4) --
/// four storage buffers, within the downlevel limit. Both list buffers pack
/// their count in element `[0]` with indices from `[1]`.
pub fn two_phase_cull_phase1_source() -> String {
    cull_shader_source_guards(true, false, CullPhase::Phase1)
}

/// WGSL for the two-phase occlusion cull, phase 2 (entry point `cs_phase2`).
///
/// Defines the `PHASE2` guard. Bindings, in order: `params` (uniform 0),
/// `instances` (storage read 1), `rejected_indices` (storage read 2 -- the
/// input list produced by phase 1), `visible_indices` (storage read_write 3),
/// `hiz_pyramid` (storage read 4) -- four storage buffers. Frustum is already
/// known to pass for every rejected entry, so phase 2 applies only the HiZ test
/// (against the rebuilt pyramid) and appends recoveries to `visible_indices`.
pub fn two_phase_cull_phase2_source() -> String {
    cull_shader_source_guards(true, false, CullPhase::Phase2)
}

/// Which cull entry point / binding layout the shader is compiled for. The
/// default (`Single`) is the #3-#5 single-phase path; the two phases are the
/// opt-in two-phase occlusion variants (#14). The phase selects exactly one of
/// the mutually-exclusive `#ifdef TWO_PHASE` / `#ifdef PHASE2` shader blocks; a
/// `Single` build defines neither guard, so the single-phase bindings and
/// `cs_main` emit byte-for-byte as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CullPhase {
    /// Single-phase cull (`cs_main`): the existing #3-#5 path.
    Single,
    /// Two-phase, phase 1 (`cs_phase1`): survivors -> visible, HiZ-only
    /// rejections -> rejected list. Always implies the HiZ test.
    Phase1,
    /// Two-phase, phase 2 (`cs_phase2`): re-test the rejected list against the
    /// fresh pyramid, appending recoveries to visible. Always implies HiZ.
    Phase2,
}

/// Core `#ifdef` resolver. `has_hiz` / `multi_batch` keep their #3-#5 meaning;
/// `phase` additionally defines `TWO_PHASE` or `PHASE2` for the two-phase
/// variants. The two-phase entry points always perform the HiZ test, so a
/// `Phase1`/`Phase2` build forces `HAS_HIZ` on (inlining `hiz_test.wgsl` and
/// keeping `sample_hiz` / `hiz_cull`). When `phase` is `Single` neither
/// two-phase guard is defined, so the resolver reproduces the single-phase
/// output exactly -- existing callers and their golden tests are unaffected.
fn cull_shader_source_guards(has_hiz: bool, multi_batch: bool, phase: CullPhase) -> String {
    let two_phase = phase == CullPhase::Phase1;
    let phase2 = phase == CullPhase::Phase2;
    // Both two-phase entry points sample the HiZ pyramid, so the helpers must
    // be inlined regardless of the caller's `has_hiz` request.
    let has_hiz = has_hiz || two_phase || phase2;

    let instance = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl"));
    let cull = include_str!(concat!(env!("OUT_DIR"), "/shaders/cull/gpu_cull.wgsl"));

    let mut out = String::new();
    out.push_str(instance);
    out.push('\n');
    if has_hiz {
        out.push_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/shaders/cull/hiz_test.wgsl"
        )));
        out.push('\n');
    }

    let is_defined = |name: &str| match name {
        "HAS_HIZ" => has_hiz,
        "MULTI_BATCH" => multi_batch,
        "TWO_PHASE" => two_phase,
        "PHASE2" => phase2,
        // Unknown guards are treated as undefined so their bodies drop, which
        // keeps an unrecognised `#ifdef` from leaking unguarded code.
        _ => false,
    };

    // Per-level state: `emit` is whether the current branch's body should be
    // kept. A level becomes inactive (body dropped) if any enclosing level is
    // inactive, regardless of the guard.
    let mut stack: Vec<bool> = Vec::new();
    let emitting = |stack: &[bool]| stack.iter().all(|&e| e);

    for line in cull.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("#ifdef") {
            let name = rest.trim();
            stack.push(is_defined(name));
            continue;
        }
        if trimmed == "#else" {
            if let Some(top) = stack.last_mut() {
                *top = !*top;
            }
            continue;
        }
        if trimmed == "#endif" {
            stack.pop();
            continue;
        }
        if !emitting(&stack) || trimmed.starts_with("#import") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Number of mip levels packed into a `hiz_pyramid` buffer of `byte_size`
/// bytes built from a `vp_w` x `vp_h` base. Accumulates per-mip element counts
/// using the same `max(base >> level, 1)` rule as `mip_dims` in
/// `acacia-post::hiz` (and `sample_hiz` in the shader) until the cumulative
/// byte count reaches `byte_size`. Deriving the count from the buffer the HiZ
/// build actually produced makes `hiz_mip_count` match for any `HiZConfig`,
/// avoiding a duplicated `max_mip_levels` that could drift out of sync.
fn hiz_mip_count_from_buffer(vp_w: u32, vp_h: u32, byte_size: u64) -> u32 {
    if vp_w == 0 || vp_h == 0 || byte_size == 0 {
        return 0;
    }
    let mut acc: u64 = 0;
    let mut levels = 0u32;
    loop {
        let w = (vp_w >> levels).max(1) as u64;
        let h = (vp_h >> levels).max(1) as u64;
        acc += w * h * 4;
        levels += 1;
        if acc >= byte_size || (w == 1 && h == 1) {
            break;
        }
    }
    levels
}

/// Configuration for the multi-batch GPU-driven cull variant (spec task #5).
///
/// When [`GpuCullFeature::multi_batch`] is `Some(this)`, the `indirect_args`
/// buffer is an `array<DrawIndexedIndirectArgs>` of `batch_count` entries (one
/// per mesh batch sharing the unlit material) and each surviving instance is
/// routed to batch `instances[idx].mesh_id`. Each batch owns the
/// `visible_indices` slot range `[b * max_per_batch, b * max_per_batch +
/// instance_count)`; `max_per_batch` is the per-batch capacity the CPU encodes
/// as `first_instance` so the per-batch segments never overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MultiBatchCull {
    /// Number of distinct mesh batches (= number of indirect-args entries).
    pub batch_count: u32,
    /// Capacity (in instances) reserved for each batch's visible_indices slice.
    pub max_per_batch: u32,
}

/// Configuration for the two-phase HiZ occlusion cull (spec task #14).
///
/// When [`GpuCullFeature::two_phase`] is `Some(this)`, the feature additionally
/// produces a `rejected_indices` storage buffer and can compile the two
/// occlusion entry points (`cs_phase1` / `cs_phase2`) on top of the existing
/// single-phase `cs_main`. The two phases eliminate the one-frame disocclusion
/// lag of single-phase HiZ:
///
/// * **Phase 1** (`cs_phase1`) culls every instance against the PRIOR frame's
///   pyramid. Survivors go to `visible_indices`; instances rejected *only* by
///   the HiZ test (frustum still passed) are appended to `rejected_indices`
///   rather than dropped.
/// * The HiZ is then rebuilt from the now-current depth (which includes the
///   phase-1 draws), and **phase 2** (`cs_phase2`) re-tests just the
///   `rejected_indices` list against that fresh pyramid, appending genuine
///   disocclusions back into `visible_indices`.
///
/// Both phases keep each list's running count in element `[0]` of the buffer
/// (indices from `[1]`) so neither compute dispatch exceeds the
/// 4-storage-buffer-per-stage limit of `wgpu::Limits::downlevel_defaults()`:
/// phase 1 binds instances + visible + rejected + hiz (4 storage); phase 2
/// binds instances + rejected + visible + hiz (4 storage). `indirect_args` is
/// not bound during either cull dispatch.
///
/// Present only on the opt-in two-phase path; absent (the default `None`) the
/// single-phase #3-#5 behaviour -- including the compiled `cs_main` shader text
/// -- is byte-for-byte unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwoPhaseCull {
    /// Capacity (in instances) reserved for the `rejected_indices` list. The
    /// buffer holds this many indices plus a leading count word, so its element
    /// count is `max_rejected + 1`. Sizing it to the worst case (every instance
    /// rejected by HiZ in phase 1) keeps the list from ever overflowing.
    pub max_rejected: u32,
}

/// Per-batch indirect-args template for the multi-batch cull variant.
///
/// The GPU cull only knows how to accumulate per-batch `instance_count`; it has
/// no view of the unified mesh layout. This resource carries the static fields
/// (`index_count` / `first_index` / `base_vertex` / `first_instance`) the CPU
/// computes when concatenating the batch meshes. Each frame the cull pass
/// uploads these templates with `instance_count` forced to zero, then the
/// shader bumps each batch's count via `atomicAdd`.
///
/// Present only on the opt-in multi-batch path; absent (the default) leaves the
/// single-batch #4 behaviour byte-identical.
pub struct MultiBatchArgs {
    /// One template per batch, in batch-index order. `instance_count` is
    /// ignored (the pass zeroes it before dispatch).
    pub args: Vec<DrawIndexedIndirectArgs>,
}

impl Resource for MultiBatchArgs {}

/// GPU-driven culling feature.
///
/// Runs a compute pass that reads the instance buffer, tests each instance
/// against the view frustum (and optionally the HiZ pyramid for occlusion),
/// and writes surviving instances to a compacted output buffer along with
/// indirect draw arguments.
///
/// Creates two compute passes:
/// 1. `upload_instances` -- writes the `instance_data` buffer from CPU data.
/// 2. `gpu_cull` -- reads `instance_data`, performs frustum/occlusion tests,
///    writes `indirect_args` and `visible_instances`.
///
/// # Single-Phase Mode (current)
///
/// Culls against the previous frame's HiZ pyramid. This has a one-frame lag
/// for newly visible objects (disocclusion), which is acceptable for most
/// scenes. The HiZ test is enabled when [`hiz_enabled`](Self::hiz_enabled) is
/// `true` and the `"hiz_pyramid"` resource is present in the render graph.
///
/// # Two-Phase Mode (future)
///
/// Phase 1: Cull against previous frame's HiZ -> draw surviving objects ->
///          rebuild HiZ from current depth.
/// Phase 2: Re-test instances that failed Phase 1 against the updated HiZ ->
///          draw newly visible objects (overdraw into same GBuffer).
///
/// This eliminates the one-frame lag at the cost of two culling dispatches
/// and two GBuffer sub-passes per frame. Implementing this requires splitting
/// the GBuffer pass into two sub-passes with a HiZ rebuild in between, which
/// is a pipeline restructuring tracked separately.
pub struct GpuCullFeature {
    /// Maximum number of instances to support.
    pub max_instances: u32,

    /// Whether to attempt HiZ occlusion culling. When `true` and the
    /// `"hiz_pyramid"` resource exists in the graph, the culling shader
    /// receives the `HAS_HIZ` define and tests instances against the
    /// previous frame's depth pyramid. When `false`, only frustum culling
    /// is performed regardless of whether the HiZ pyramid is available.
    pub hiz_enabled: bool,

    /// Opt-in multi-batch routing (spec task #5). `None` (the default) builds
    /// the single-batch #4 variant: one `DrawIndexedIndirectArgs` record and
    /// the `cs_main` path that appends to one visible list. `Some` compiles the
    /// shader with `MULTI_BATCH`, sizes `indirect_args` as a `batch_count`-entry
    /// array, and routes each instance to batch `mesh_id`.
    pub multi_batch: Option<MultiBatchCull>,

    /// Opt-in two-phase HiZ occlusion cull (spec task #14). `None` (the
    /// default) leaves the single-phase #3-#5 behaviour byte-identical. `Some`
    /// additionally produces a `rejected_indices` buffer and enables the
    /// `cs_phase1` / `cs_phase2` entry points so a falsely-occluded instance is
    /// recovered the same frame instead of after a one-frame lag. See
    /// [`TwoPhaseCull`] for the binding-budget and packing details.
    pub two_phase: Option<TwoPhaseCull>,
}

impl Default for GpuCullFeature {
    fn default() -> Self {
        Self {
            max_instances: 65_536,
            hiz_enabled: true,
            multi_batch: None,
            two_phase: None,
        }
    }
}

impl GpuCullFeature {
    /// Byte size of the indirect args buffer. Single-batch is one 20-byte
    /// record; multi-batch is one record per batch (`batch_count * 20`), still
    /// at least one record so an empty array never sizes the buffer to zero.
    pub fn indirect_args_size(&self) -> u64 {
        match self.multi_batch {
            Some(mb) => DRAW_INDIRECT_ARGS_SIZE * u64::from(mb.batch_count.max(1)),
            None => DRAW_INDIRECT_ARGS_SIZE,
        }
    }

    /// Byte size of the visible-instances buffer.
    pub fn visible_instances_size(&self) -> u64 {
        u64::from(self.max_instances) * 4
    }

    /// Byte size of the instance data buffer.
    pub fn instance_data_size(&self) -> u64 {
        u64::from(self.max_instances) * INSTANCE_DATA_STRIDE
    }

    /// Byte size of the `rejected_indices` buffer for the two-phase path, or
    /// `None` when two-phase is disabled. The buffer holds `max_rejected`
    /// indices plus a leading count word: `(max_rejected + 1) * 4` bytes. The
    /// rejected capacity defaults to `max_instances` (worst case: every
    /// instance rejected by HiZ in phase 1) when `max_rejected` is left at 0.
    pub fn rejected_indices_size(&self) -> Option<u64> {
        self.two_phase.map(|tp| {
            let cap = if tp.max_rejected == 0 {
                self.max_instances
            } else {
                tp.max_rejected
            };
            (u64::from(cap) + 1) * 4
        })
    }
}

impl RenderFeature for GpuCullFeature {
    fn id(&self) -> &'static str {
        "acacia::gpu_cull"
    }

    fn name(&self) -> &str {
        "GPU Culling"
    }

    fn description(&self) -> &str {
        "Frustum and occlusion culling on the GPU"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        let mut produces = vec![
            PipelineSlot::Buffer("instance_data".into()),
            PipelineSlot::Buffer("indirect_args".into()),
            PipelineSlot::Buffer("visible_instances".into()),
        ];
        // The rejected list is an extra output only on the opt-in two-phase
        // path; the default single-phase feature produces exactly the three
        // buffers above, so existing callers see no new resource.
        if self.two_phase.is_some() {
            produces.push(PipelineSlot::Buffer("rejected_instances".into()));
        }
        produces
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let instance_data_size = self.instance_data_size();
        let indirect_args_size = self.indirect_args_size();
        let visible_instances_size = self.visible_instances_size();
        let hiz_enabled = self.hiz_enabled;
        let multi_batch = self.multi_batch;
        let rejected_indices_size = self.rejected_indices_size();
        // Same source the HiZ build uses for its base dims (acacia-post::hiz),
        // so viewport_size and the derived mip count agree with the pyramid.
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();

        // Pass 1: Upload instance data from CPU to GPU storage buffer.
        graph.add_compute_pass("upload_instances", |b| {
            b.write_buffer(
                "instance_data",
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                instance_data_size,
            );
            b.set_compute_execute(move |_ctx, _res| {
                // The actual upload happens via queue.write_buffer from the
                // InstanceBuffer resource. This pass declares the buffer so
                // the render graph can track its lifetime.
            });
        });

        // Pass 2: GPU culling -- read instances, write compacted results.
        graph.add_compute_pass("gpu_cull", |b| {
            b.read_buffer("instance_data");
            // COPY_SRC is included so the `indirect_args.instance_count`
            // field can be read back from the GPU for parity tests against
            // the CPU reference culling implementation (spec property #7).
            // COPY_DST is required because the execute closure resets the args
            // to zero via `queue.write_buffer` before the atomicAdd compaction;
            // without it, running this pass through the render graph (as the
            // GPU-driven draw path does) trips a wgpu usage-validation error.
            b.write_buffer(
                "indirect_args",
                wgpu::BufferUsages::INDIRECT
                    | wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                indirect_args_size,
            );
            b.write_buffer(
                "visible_instances",
                wgpu::BufferUsages::STORAGE,
                visible_instances_size,
            );

            // Two-phase only: declare the rejected-list buffer so the resource
            // exists and is tracked. Phase 1 fills it with the HiZ-only
            // rejections (count packed in element [0]); phase 2 consumes it.
            // COPY_SRC/COPY_DST let an orchestrator reset its count word and
            // read the list back. Absent on the single-phase path, so the
            // default feature's resource set is unchanged.
            if let Some(size) = rejected_indices_size {
                b.write_buffer(
                    "rejected_instances",
                    wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                    size,
                );
            }

            // Optionally read HiZ pyramid for occlusion culling. The
            // dependency is declared only when hiz_enabled is true AND the
            // hiz_pyramid resource is already present in the graph (i.e.,
            // HiZBuildFeature has been registered). When both conditions
            // hold, the culling shader is compiled with the HAS_HIZ define,
            // enabling the HiZ occlusion test against the previous frame's
            // depth pyramid.
            let has_hiz = hiz_enabled && b.has_resource("hiz_pyramid");
            if has_hiz {
                b.read_buffer("hiz_pyramid");
            }

            b.set_compute_execute_with_world(move |ctx, world, res| {
                // Resolve the graph-allocated buffers. A missing resource means
                // the graph was built without this pass's outputs, in which case
                // there is nothing to dispatch.
                let resolve = |name: &str| {
                    res.resource_names
                        .get(name)
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|handle| res.buffers.get(handle).ok())
                };
                let (Some(instance_buffer), Some(indirect_buffer), Some(visible_buffer)) = (
                    resolve("instance_data"),
                    resolve("indirect_args"),
                    resolve("visible_instances"),
                ) else {
                    return;
                };

                // The HiZ occlusion path is active only when the dependency was
                // declared at build time AND the pyramid buffer is resolvable.
                let hiz_buffer = if has_hiz {
                    resolve("hiz_pyramid")
                } else {
                    None
                };
                let use_hiz = hiz_buffer.is_some();

                let device = res.gpu.device();
                let queue = res.gpu.queue();

                // Upload the CPU instance records and reset the indirect args so
                // the shader's atomicAdd starts from zero. The `upload_instances`
                // pass only declares the buffer; the write happens here so it is
                // ordered before the dispatch within the same submission.
                let all_bytes = world
                    .get_resource::<InstanceBuffer>()
                    .map(|b| b.as_bytes())
                    .unwrap_or(&[]);
                // Clamp to the allocated capacity so an oversized scene cannot
                // overrun the instance_data / visible_instances buffers.
                let capacity = (instance_buffer.size() / INSTANCE_DATA_STRIDE) as usize;
                let instance_bytes = &all_bytes[..all_bytes
                    .len()
                    .min(capacity * INSTANCE_DATA_STRIDE as usize)];
                let instance_count = (instance_bytes.len() / INSTANCE_DATA_STRIDE as usize) as u32;
                // Reset the indirect args so the shader's atomicAdd starts from
                // zero. Single-batch zeroes the lone 20-byte record. Multi-batch
                // uploads the CPU-computed per-batch templates (index_count /
                // first_index / base_vertex / first_instance) with instance_count
                // forced to zero, so the GPU only accumulates the counts.
                match multi_batch {
                    None => {
                        queue.write_buffer(
                            indirect_buffer,
                            0,
                            &[0u8; DRAW_INDIRECT_ARGS_SIZE as usize],
                        );
                    }
                    Some(mb) => {
                        let batch_count = mb.batch_count.max(1) as usize;
                        let mut reset = vec![DrawIndexedIndirectArgs::default(); batch_count];
                        if let Some(template) = world.get_resource::<MultiBatchArgs>() {
                            for (dst, src) in reset.iter_mut().zip(template.args.iter()) {
                                *dst = *src;
                                dst.instance_count = 0;
                            }
                        }
                        queue.write_buffer(indirect_buffer, 0, bytemuck::cast_slice(&reset));
                    }
                }

                // Zero instances: the indirect args are already a well-formed
                // zero-count record. Skip the dispatch so we never bind the
                // (possibly zero-sized) instance/visible buffers, matching the
                // "no GPU error" contract for an empty scene.
                if instance_count == 0 {
                    return;
                }
                queue.write_buffer(instance_buffer, 0, instance_bytes);

                let (frustum, view_proj) = active_camera_frustum(world);
                let mut frustum_planes = [[0.0f32; 4]; 6];
                for (i, plane) in frustum.planes.iter().enumerate() {
                    frustum_planes[i] = plane.to_array();
                }
                // viewport_size must be the base dims the pyramid was built
                // from (sample_hiz derives its per-mip offsets from these), and
                // hiz_mip_count must not exceed the pyramid's actual level count
                // (the shader clamps the selected mip to hiz_mip_count - 1).
                let hiz_mip_count = hiz_buffer
                    .map(|b| hiz_mip_count_from_buffer(vp_width, vp_height, b.size()))
                    .unwrap_or(0);
                let params = CullParamsGpu {
                    frustum_planes,
                    view_proj: view_proj.to_cols_array(),
                    viewport_size: [vp_width as f32, vp_height as f32],
                    instance_count,
                    hiz_mip_count,
                };
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("gpu_cull_params"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                // Bindings 0-3 are always present; binding 4 (the HiZ pyramid,
                // read-only storage) is added only on the HiZ path so the
                // frustum-only layout stays byte-for-byte unchanged and matches
                // the shader variant compiled without HAS_HIZ.
                let mut layout_entries = vec![
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ];
                if use_hiz {
                    layout_entries.push(wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    });
                }
                let bind_group_layout =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("gpu_cull_bgl"),
                        entries: &layout_entries,
                    });

                let mut bind_entries = vec![
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: instance_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: indirect_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: visible_buffer.as_entire_binding(),
                    },
                ];
                if let Some(hiz) = hiz_buffer {
                    bind_entries.push(wgpu::BindGroupEntry {
                        binding: 4,
                        resource: hiz.as_entire_binding(),
                    });
                }
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("gpu_cull_bg"),
                    layout: &bind_group_layout,
                    entries: &bind_entries,
                });

                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("gpu_cull_layout"),
                        bind_group_layouts: &[&bind_group_layout],
                        immediate_size: 0,
                    });

                let shader_source = cull_shader_source_with(use_hiz, multi_batch.is_some());
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("gpu_cull_shader"),
                    source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                });

                let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("gpu_cull_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

                let workgroups = instance_count.div_ceil(64);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(workgroups, 1, 1);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pass::PassKind;
    use acacia_gpu::TextureHandle;

    fn default_feature() -> GpuCullFeature {
        GpuCullFeature::default()
    }

    // --- Metadata tests ---

    #[test]
    fn feature_id() {
        assert_eq!(default_feature().id(), "acacia::gpu_cull");
    }

    #[test]
    fn feature_name() {
        assert_eq!(default_feature().name(), "GPU Culling");
    }

    #[test]
    fn feature_description() {
        assert_eq!(
            default_feature().description(),
            "Frustum and occlusion culling on the GPU"
        );
    }

    #[test]
    fn feature_is_active_by_default() {
        assert!(default_feature().is_active());
    }

    #[test]
    fn requires_no_external_buffers() {
        let reqs = default_feature().requires();
        assert!(reqs.is_empty());
    }

    #[test]
    fn produces_instance_data_indirect_args_and_visible_instances() {
        let prods = default_feature().produces();
        assert_eq!(prods.len(), 3);
        assert_eq!(prods[0], PipelineSlot::Buffer("instance_data".into()));
        assert_eq!(prods[1], PipelineSlot::Buffer("indirect_args".into()));
        assert_eq!(prods[2], PipelineSlot::Buffer("visible_instances".into()));
    }

    // --- Buffer size tests ---

    #[test]
    fn indirect_args_size_is_20_bytes() {
        let feature = default_feature();
        assert_eq!(feature.indirect_args_size(), 20);
    }

    #[test]
    fn visible_instances_size_matches_max() {
        let feature = GpuCullFeature {
            max_instances: 1024,
            ..Default::default()
        };
        assert_eq!(feature.visible_instances_size(), 1024 * 4);
    }

    #[test]
    fn instance_data_size_matches_max() {
        let feature = GpuCullFeature {
            max_instances: 1024,
            ..Default::default()
        };
        assert_eq!(feature.instance_data_size(), 1024 * 112);
    }

    #[test]
    fn zero_max_instances_sizes() {
        let feature = GpuCullFeature {
            max_instances: 0,
            ..Default::default()
        };
        assert_eq!(feature.indirect_args_size(), 20);
        assert_eq!(feature.visible_instances_size(), 0);
        assert_eq!(feature.instance_data_size(), 0);
    }

    // --- Graph construction tests ---

    fn build_graph(feature: &GpuCullFeature) -> RenderGraph {
        let world = World::new();
        let mut graph = RenderGraph::new(1920, 1080);
        feature.build(&mut graph, &world);
        graph
    }

    #[test]
    fn build_creates_two_compute_passes() {
        let graph = build_graph(&default_feature());
        assert_eq!(graph.pass_count(), 2);
        assert_eq!(graph.passes[0].kind, PassKind::Compute);
        assert_eq!(graph.passes[1].kind, PassKind::Compute);
    }

    #[test]
    fn build_pass_names() {
        let graph = build_graph(&default_feature());
        assert_eq!(graph.passes[0].name, "upload_instances");
        assert_eq!(graph.passes[1].name, "gpu_cull");
    }

    #[test]
    fn build_creates_expected_resources() {
        let graph = build_graph(&default_feature());
        // instance_data, indirect_args, visible_instances
        assert_eq!(graph.resource_count(), 3);
        assert!(graph.resource_names.contains_key("instance_data"));
        assert!(graph.resource_names.contains_key("indirect_args"));
        assert!(graph.resource_names.contains_key("visible_instances"));
    }

    #[test]
    fn gpu_cull_reads_instance_data() {
        let graph = build_graph(&default_feature());
        let gpu_cull_pass = &graph.passes[1];
        assert_eq!(gpu_cull_pass.buffer_reads.len(), 1);
        let instance_data_id = graph.resource_names["instance_data"];
        assert_eq!(gpu_cull_pass.buffer_reads[0], instance_data_id);
    }

    #[test]
    fn gpu_cull_writes_two_buffers() {
        let graph = build_graph(&default_feature());
        let gpu_cull_pass = &graph.passes[1];
        assert_eq!(gpu_cull_pass.buffer_writes.len(), 2);
    }

    #[test]
    fn upload_comes_before_cull_in_compiled_graph() {
        let feature = default_feature();
        let world = World::new();
        let mut graph = RenderGraph::new(1920, 1080);
        feature.build(&mut graph, &world);

        // Add a consumer so the passes are not dead-eliminated, plus an output.
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("consumer", |b| {
            b.read_buffer("indirect_args");
            b.read_buffer("visible_instances");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let names: Vec<&str> = compiled
            .pass_order
            .iter()
            .map(|id| graph.passes[id.0 as usize].name.as_str())
            .collect();

        let upload_idx = names.iter().position(|&n| n == "upload_instances").unwrap();
        let cull_idx = names.iter().position(|&n| n == "gpu_cull").unwrap();
        assert!(
            upload_idx < cull_idx,
            "upload_instances (idx {upload_idx}) must precede gpu_cull (idx {cull_idx})"
        );
    }

    #[test]
    fn zero_max_instances_builds_without_error() {
        let feature = GpuCullFeature {
            max_instances: 0,
            ..Default::default()
        };
        let graph = build_graph(&feature);
        assert_eq!(graph.pass_count(), 2);
        assert_eq!(graph.resource_count(), 3);
    }

    // --- HiZ field tests ---

    #[test]
    fn default_has_hiz_enabled() {
        let feature = default_feature();
        assert!(feature.hiz_enabled);
    }

    #[test]
    fn hiz_disabled_builds_without_hiz_pyramid() {
        let feature = GpuCullFeature {
            hiz_enabled: false,
            ..Default::default()
        };
        let graph = build_graph(&feature);
        // Should still produce the same 3 resources (no hiz_pyramid read).
        assert_eq!(graph.resource_count(), 3);
        assert!(!graph.resource_names.contains_key("hiz_pyramid"));
    }

    #[test]
    fn hiz_enabled_without_pyramid_resource_builds_ok() {
        // hiz_enabled is true, but no HiZBuildFeature was registered so
        // hiz_pyramid does not exist in the graph. The feature should
        // gracefully skip the HiZ dependency.
        let feature = GpuCullFeature {
            hiz_enabled: true,
            ..Default::default()
        };
        let graph = build_graph(&feature);
        assert_eq!(graph.resource_count(), 3);
        assert!(!graph.resource_names.contains_key("hiz_pyramid"));
    }

    #[test]
    fn dead_pass_elimination_removes_unconsumed_passes() {
        let feature = default_feature();
        let world = World::new();
        let mut graph = RenderGraph::new(1920, 1080);
        feature.build(&mut graph, &world);

        // Set up an output that does NOT consume indirect_args or visible_instances.
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("unrelated", |b| {
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let names: Vec<&str> = compiled
            .pass_order
            .iter()
            .map(|id| graph.passes[id.0 as usize].name.as_str())
            .collect();

        // gpu_cull and upload_instances should be eliminated
        assert!(
            !names.contains(&"gpu_cull"),
            "gpu_cull should be dead-eliminated when its outputs are not consumed"
        );
        assert!(
            !names.contains(&"upload_instances"),
            "upload_instances should be dead-eliminated when its output is not consumed"
        );
    }

    // --- Two-phase occlusion (#14) ---

    #[test]
    fn default_two_phase_is_none() {
        assert!(default_feature().two_phase.is_none());
    }

    #[test]
    fn single_phase_produces_three_resources() {
        // The opt-in two-phase output must not leak into the default feature.
        let prods = default_feature().produces();
        assert_eq!(prods.len(), 3);
        assert!(!prods
            .iter()
            .any(|p| matches!(p, PipelineSlot::Buffer(n) if n == "rejected_instances")));
    }

    #[test]
    fn two_phase_produces_rejected_buffer() {
        let feature = GpuCullFeature {
            two_phase: Some(TwoPhaseCull { max_rejected: 0 }),
            ..Default::default()
        };
        let prods = feature.produces();
        assert_eq!(prods.len(), 4);
        assert_eq!(
            prods[3],
            PipelineSlot::Buffer("rejected_instances".into()),
            "two-phase adds the rejected list as a fourth output"
        );
    }

    #[test]
    fn rejected_indices_size_none_when_disabled() {
        assert_eq!(default_feature().rejected_indices_size(), None);
    }

    #[test]
    fn rejected_indices_size_defaults_to_max_instances_plus_count() {
        // max_rejected = 0 means "size for the worst case (every instance)".
        let feature = GpuCullFeature {
            max_instances: 1024,
            two_phase: Some(TwoPhaseCull { max_rejected: 0 }),
            ..Default::default()
        };
        // (1024 indices + 1 count word) * 4 bytes.
        assert_eq!(feature.rejected_indices_size(), Some((1024 + 1) * 4));
    }

    #[test]
    fn rejected_indices_size_uses_explicit_capacity() {
        let feature = GpuCullFeature {
            max_instances: 1024,
            two_phase: Some(TwoPhaseCull { max_rejected: 16 }),
            ..Default::default()
        };
        assert_eq!(feature.rejected_indices_size(), Some((16 + 1) * 4));
    }

    #[test]
    fn two_phase_build_declares_rejected_resource() {
        let feature = GpuCullFeature {
            two_phase: Some(TwoPhaseCull { max_rejected: 0 }),
            ..Default::default()
        };
        let graph = build_graph(&feature);
        // instance_data, indirect_args, visible_instances, rejected_instances.
        assert_eq!(graph.resource_count(), 4);
        assert!(graph.resource_names.contains_key("rejected_instances"));
    }

    #[test]
    fn single_phase_build_has_no_rejected_resource() {
        let graph = build_graph(&default_feature());
        assert_eq!(graph.resource_count(), 3);
        assert!(!graph.resource_names.contains_key("rejected_instances"));
    }

    // --- Shader resolver: gating keeps single-phase byte-identical ---

    /// Every single-phase variant must compile `cs_main` and must NOT leak any
    /// two-phase guard, binding, or entry point. This is the byte-identity
    /// guarantee for the existing #3-#5 path expressed structurally: the
    /// `TWO_PHASE` / `PHASE2` blocks are fully dropped when their guard is off.
    #[test]
    fn single_phase_shader_excludes_two_phase_constructs() {
        for has_hiz in [false, true] {
            for multi_batch in [false, true] {
                let src = cull_shader_source_with(has_hiz, multi_batch);
                assert!(src.contains("fn cs_main"), "single-phase keeps cs_main");
                assert!(
                    !src.contains("fn cs_phase1") && !src.contains("fn cs_phase2"),
                    "single-phase must not emit phase entry points (hiz={has_hiz}, mb={multi_batch})"
                );
                assert!(
                    !src.contains("rejected_indices"),
                    "single-phase must not emit the rejected binding"
                );
                // The single-phase visible binding is a plain u32 array, never
                // the atomic-array form the two-phase path uses.
                assert!(
                    src.contains("visible_indices: array<u32>"),
                    "single-phase keeps the plain u32 visible binding"
                );
            }
        }
    }

    /// The `Single` resolver path is independent of the (forced-on) HiZ in the
    /// two-phase builders: building `Single` must be exactly the legacy
    /// two-argument output, with no phase guards consulted.
    #[test]
    fn single_phase_guards_match_legacy_two_arg() {
        for has_hiz in [false, true] {
            for multi_batch in [false, true] {
                assert_eq!(
                    cull_shader_source_guards(has_hiz, multi_batch, CullPhase::Single),
                    cull_shader_source_with(has_hiz, multi_batch),
                    "CullPhase::Single must equal the legacy resolver output"
                );
            }
        }
    }

    #[test]
    fn phase1_shader_has_phase1_entry_and_bindings() {
        let src = two_phase_cull_phase1_source();
        assert!(src.contains("fn cs_phase1"), "phase 1 emits cs_phase1");
        assert!(!src.contains("fn cs_main"), "phase 1 drops cs_main");
        assert!(!src.contains("fn cs_phase2"), "phase 1 drops cs_phase2");
        // Phase-1 bindings: visible(2), rejected(3) as atomic arrays, hiz(4).
        assert!(src.contains(
            "@group(0) @binding(2) var<storage, read_write> visible_indices: array<atomic<u32>>"
        ));
        assert!(src.contains(
            "@group(0) @binding(3) var<storage, read_write> rejected_indices: array<atomic<u32>>"
        ));
        assert!(src.contains("@group(0) @binding(4) var<storage, read> hiz_pyramid"));
        // HiZ helpers must be inlined for the occlusion test.
        assert!(src.contains("fn hiz_cull"), "phase 1 needs the HiZ helpers");
        // The single-phase `indirect_args` storage binding must not be emitted
        // (the unused `struct DrawIndexedIndirectArgs` may remain; only the
        // binding counts against the storage-buffer budget).
        assert!(
            !src.contains("var<storage, read_write> indirect_args"),
            "phase 1 must not bind indirect_args"
        );
    }

    #[test]
    fn phase2_shader_has_phase2_entry_and_bindings() {
        let src = two_phase_cull_phase2_source();
        assert!(src.contains("fn cs_phase2"), "phase 2 emits cs_phase2");
        assert!(!src.contains("fn cs_main"), "phase 2 drops cs_main");
        assert!(!src.contains("fn cs_phase1"), "phase 2 drops cs_phase1");
        // Phase-2 bindings: rejected(2) read-only input, visible(3) rw, hiz(4).
        assert!(
            src.contains("@group(0) @binding(2) var<storage, read> rejected_indices: array<u32>")
        );
        assert!(src.contains(
            "@group(0) @binding(3) var<storage, read_write> visible_indices: array<atomic<u32>>"
        ));
        assert!(src.contains("@group(0) @binding(4) var<storage, read> hiz_pyramid"));
        assert!(src.contains("fn hiz_cull"), "phase 2 needs the HiZ helpers");
        assert!(
            !src.contains("var<storage, read_write> indirect_args"),
            "phase 2 must not bind indirect_args"
        );
    }

    /// All five resolver variants (single-phase x {hiz, multi_batch} plus the
    /// two phases) must parse and validate as WGSL. naga is reached through the
    /// `wgpu` re-export so no extra dependency is needed. This proves the
    /// `#ifdef` gating never emits a malformed module -- including that the
    /// single-phase path is unaffected by the new guards.
    #[test]
    fn all_cull_variants_are_valid_wgsl() {
        use wgpu::naga;
        let mut variants: Vec<(&str, String)> = Vec::new();
        for has_hiz in [false, true] {
            for multi_batch in [false, true] {
                let label = match (has_hiz, multi_batch) {
                    (false, false) => "single",
                    (true, false) => "single+hiz",
                    (false, true) => "single+mb",
                    (true, true) => "single+hiz+mb",
                };
                variants.push((label, cull_shader_source_with(has_hiz, multi_batch)));
            }
        }
        variants.push(("phase1", two_phase_cull_phase1_source()));
        variants.push(("phase2", two_phase_cull_phase2_source()));

        for (label, src) in &variants {
            let module = naga::front::wgsl::parse_str(src)
                .unwrap_or_else(|e| panic!("{label} variant failed to parse: {e:?}\n{src}"));
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            );
            validator
                .validate(&module)
                .unwrap_or_else(|e| panic!("{label} variant failed to validate: {e:?}"));
        }
    }
}
