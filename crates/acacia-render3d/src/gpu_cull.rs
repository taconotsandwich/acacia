use std::collections::BTreeSet;

use crate::indirect::DrawIndexedIndirectArgs;
use crate::instance_buffer::InstanceBuffer;
use acacia_ecs::Resource;
use acacia_gpu::StreamedBuffer;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, ComputePipelineDescriptor, PipelineCompilationOptions,
    PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType};
use acacia_rhi::{BufferUsages, ShaderStages};
use acacia_shader::{ShaderVariantCache, VariantKey};

#[cfg(test)]
#[path = "tests/gpu_cull/shader/mod.rs"]
mod shader;

#[cfg(test)]
use shader::{CullPhase, cull_shader_source_guards, cull_shader_source_with};
#[cfg(test)]
use shader::{two_phase_cull_phase1_source, two_phase_cull_phase2_source};

/// Size of `DrawIndexedIndirectArgs` in bytes (5 x u32 = 20 bytes).
const DRAW_INDIRECT_ARGS_SIZE: u64 = 20;

/// Size of a single `InstanceData` struct in bytes.
const INSTANCE_DATA_STRIDE: u64 = 176;

/// GPU-side `CullParams` matching the WGSL struct in `shaders/cull/gpu_cull.wgsl`.
/// std140 layout: 6 `vec4<f32>` planes (96) + `mat4x4<f32>` (64) +
/// `vec2<f32>` viewport (8) + 3 `u32` scalars (12), padded to the struct's
/// 16-byte alignment = 192 bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CullParamsGpu {
    frustum_planes: [[f32; 4]; 6],
    view_proj: [f32; 16],
    viewport_size: [f32; 2],
    instance_count: u32,
    hiz_mip_count: u32,
    max_per_batch: u32,
    _padding: [u32; 3],
}

const _: () = assert!(std::mem::size_of::<CullParamsGpu>() == 192);

/// Configuration for the multi-batch GPU-driven cull variant.
///
/// When [`AcaciaGpuCullFeature::multi_batch`] is `Some(this)`, the `indirect_args`
/// buffer is an `array<DrawIndexedIndirectArgs>` of `batch_count` entries (one
/// per mesh batch sharing the unlit material) and each surviving instance is
/// routed to batch `instances[idx].mesh_id` (the 0-based batch index in this
/// `InstanceBuffer` path, distinct from the 1-based `InstanceTable` receiver
/// slot written into compacted records by `opaque_compact.wgsl`). Each batch
/// owns the `visible_indices` slot range `[b * max_per_batch, b * max_per_batch
/// + instance_count)`, so the per-batch segments never overlap. The pass sets
/// each batch's `first_instance` to its segment start only on devices with
/// `INDIRECT_FIRST_INSTANCE`; see [`crate::CulledDraws`] for the draw side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MultiBatchCull {
    /// Number of distinct mesh batches (= number of indirect-args entries).
    pub batch_count: u32,
    /// Capacity (in instances) reserved for each batch's visible_indices
    /// slice; a multiple of [`crate::CULL_SEGMENT_INSTANCES`].
    pub max_per_batch: u32,
}

/// Configuration for the two-phase HiZ occlusion cull.
///
/// When [`AcaciaGpuCullFeature::two_phase`] is `Some(this)`, the feature additionally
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
/// portable four-storage-buffer-per-stage baseline:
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
/// (`index_count` / `first_index` / `base_vertex`) the CPU computes when
/// concatenating the batch meshes. Each frame the cull pass uploads these
/// templates with `instance_count` forced to zero and `first_instance` set
/// from the batch's segment, then the shader bumps each batch's count via
/// `atomicAdd`.
///
/// Present only on the opt-in multi-batch path; absent (the default) leaves the
/// single-batch #4 behaviour byte-identical.
pub struct MultiBatchArgs {
    /// One template per batch, in batch-index order. `instance_count` and
    /// `first_instance` are ignored (the pass sets both before dispatch).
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
pub(crate) fn multi_batch_reset_args(
    template: &[DrawIndexedIndirectArgs],
    batch_count: u32,
    max_per_batch: u32,
    segments: bool,
) -> Vec<DrawIndexedIndirectArgs> {
    let mut reset = vec![DrawIndexedIndirectArgs::default(); batch_count.max(1) as usize];
    for (batch, (dst, src)) in (0u32..).zip(reset.iter_mut().zip(template.iter())) {
        *dst = DrawIndexedIndirectArgs {
            instance_count: 0,
            first_instance: if segments { batch * max_per_batch } else { 0 },
            ..*src
        };
    }
    reset
}

pub struct AcaciaGpuCullFeature {
    /// Maximum number of instances to support.
    pub max_instances: u32,

    /// Whether to attempt HiZ occlusion culling. When `true` and the
    /// `"hiz_pyramid"` resource exists in the graph, the culling shader
    /// receives the `HAS_HIZ` define and tests instances against the
    /// previous frame's depth pyramid. When `false`, only frustum culling
    /// is performed regardless of whether the HiZ pyramid is available.
    pub hiz_enabled: bool,

    /// Opt-in multi-batch routing. `None` (the default) builds
    /// the single-batch variant: one `DrawIndexedIndirectArgs` record and
    /// the `cs_main` path that appends to one visible list. `Some` compiles the
    /// shader with `MULTI_BATCH`, sizes `indirect_args` as a `batch_count`-entry
    /// array, and routes each instance to 0-based batch index `mesh_id` (a role
    /// exclusive to this `InstanceBuffer` path; see [`crate::InstanceData::mesh_id`]).
    pub multi_batch: Option<MultiBatchCull>,

    /// Opt-in two-phase HiZ occlusion cull. `None` (the
    /// default) leaves the single-phase behaviour byte-identical. `Some`
    /// additionally produces a `rejected_indices` buffer and enables the
    /// `cs_phase1` / `cs_phase2` entry points so a falsely-occluded instance is
    /// recovered the same frame instead of after a one-frame lag. See
    /// [`TwoPhaseCull`] for the binding-budget and packing details.
    pub two_phase: Option<TwoPhaseCull>,

    /// The copies the cull parameters stream through. A caller that builds
    /// the feature anew each frame keeps one stream across frames and hands
    /// each feature a clone, so a still view writes its parameters once.
    pub params: StreamedBuffer,
}

impl Default for AcaciaGpuCullFeature {
    fn default() -> Self {
        Self {
            max_instances: 65_536,
            hiz_enabled: true,
            multi_batch: None,
            two_phase: None,
            params: StreamedBuffer::new("gpu_cull_params", BufferUsages::UNIFORM),
        }
    }
}

impl AcaciaGpuCullFeature {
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

impl AcaciaRenderFeature for AcaciaGpuCullFeature {
    fn id(&self) -> &'static str {
        "acacia::gpu_cull"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::BeforeRendering)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "GPU Culling"
    }

    fn description(&self) -> &str {
        "Frustum and occlusion culling on the GPU"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            let instance_data_size = self.instance_data_size();
            let indirect_args_size = self.indirect_args_size();
            let visible_instances_size = self.visible_instances_size();
            let hiz_enabled = self.hiz_enabled;
            let multi_batch = self.multi_batch;
            let rejected_indices_size = self.rejected_indices_size();
            let params_stream = self.params.clone();
            // Same source the HiZ build uses for its base dims (acacia-post::hiz),
            // so viewport_size and the derived mip count agree with the pyramid.
            let vp_width = graph.viewport_width();
            let vp_height = graph.viewport_height();

            // Pass 1: Upload instance data from CPU to GPU storage buffer.
            graph.add_compute_pass("upload_instances", |b| {
                b.write_buffer(
                    "instance_data",
                    acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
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
                let instance_id = b.read_buffer("instance_data");
                // COPY_SRC is included so the `indirect_args.instance_count`
                // field can be read back from the GPU for parity tests against
                // the CPU reference culling implementation.
                // COPY_DST is required because the execute closure resets the args
                // to zero via `queue.write_buffer` before the atomicAdd compaction;
                // without it, running this pass through the render graph (as the
                // GPU-driven draw path does) trips a wgpu usage-validation error.
                let indirect_id = b.write_buffer(
                    "indirect_args",
                    acacia_rhi::BufferUsages::INDIRECT
                        | acacia_rhi::BufferUsages::STORAGE
                        | acacia_rhi::BufferUsages::COPY_SRC
                        | acacia_rhi::BufferUsages::COPY_DST,
                    indirect_args_size,
                );
                let visible_id = b.write_buffer(
                    "visible_instances",
                    acacia_rhi::BufferUsages::STORAGE,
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
                        acacia_rhi::BufferUsages::STORAGE
                            | acacia_rhi::BufferUsages::COPY_SRC
                            | acacia_rhi::BufferUsages::COPY_DST,
                        size,
                    );
                }

                // Optionally read HiZ pyramid for occlusion culling. The
                // dependency is declared only when hiz_enabled is true AND the
                // hiz_pyramid resource is already present in the graph (i.e.,
                // AcaciaHiZBuildFeature has been registered). When both conditions
                // hold, the culling shader is compiled with the HAS_HIZ define,
                // enabling the HiZ occlusion test against the previous frame's
                // depth pyramid.
                let hiz_id = (hiz_enabled && b.has_resource("hiz_pyramid")).then(|| b.read_buffer("hiz_pyramid"));

                b.set_compute_execute_with_world(move |ctx, world, res| {
                    // Resolve the graph-allocated buffers. A missing resource means
                    // the graph was built without this pass's outputs, in which case
                    // there is nothing to dispatch.
                    let resolve = |id| {
                        res.allocations
                            .buffer_handle(id)
                            .and_then(|handle| res.buffers.get(handle).ok())
                    };
                    let (Some(instance_buffer), Some(indirect_buffer), Some(visible_buffer)) =
                        (resolve(instance_id), resolve(indirect_id), resolve(visible_id))
                    else {
                        return;
                    };

                    // The HiZ occlusion path is active only when the dependency was
                    // declared at build time AND the pyramid buffer is resolvable.
                    let hiz_buffer = hiz_id.and_then(resolve);
                    let use_hiz = hiz_buffer.is_some();

                    // Upload the CPU instance records and reset the indirect args so
                    // the shader's atomicAdd starts from zero. The `upload_instances`
                    // pass only declares the buffer; the write happens here so it is
                    // ordered before the dispatch within the same submission.
                    let instance_data = world.get_resource::<InstanceBuffer>();
                    let all_bytes = instance_data.as_ref().map(|buffer| buffer.as_bytes()).unwrap_or(&[]);
                    // Clamp to the allocated capacity so an oversized scene cannot
                    // overrun the instance_data / visible_instances buffers.
                    let capacity = (instance_buffer.size() / INSTANCE_DATA_STRIDE) as usize;
                    let instance_bytes = &all_bytes[..all_bytes.len().min(capacity * INSTANCE_DATA_STRIDE as usize)];
                    let instance_count = (instance_bytes.len() / INSTANCE_DATA_STRIDE as usize) as u32;
                    // Reset the indirect args so the shader's atomicAdd starts from
                    // zero. Single-batch zeroes the lone 20-byte record. Multi-batch
                    // uploads the CPU-computed per-batch templates (index_count /
                    // first_index / base_vertex) with instance_count forced to zero,
                    // so the GPU only accumulates the counts. A batch starts at its
                    // segment only where a non-zero first_instance is valid.
                    match multi_batch {
                        None => {
                            ctx.write_buffer(indirect_buffer, 0, &[0u8; DRAW_INDIRECT_ARGS_SIZE as usize]);
                        }
                        Some(mb) => {
                            let segments = crate::supports_indirect_first_instance(res.gpu);
                            let template = world.get_resource::<MultiBatchArgs>();
                            let args = template.as_deref().map_or(&[][..], |template| &template.args);
                            let reset = multi_batch_reset_args(args, mb.batch_count, mb.max_per_batch, segments);
                            ctx.write_buffer(indirect_buffer, 0, bytemuck::cast_slice(&reset));
                        }
                    }

                    // Zero instances: the indirect args are already a well-formed
                    // zero-count record. Skip the dispatch so we never bind the
                    // (possibly zero-sized) instance/visible buffers, matching the
                    // "no GPU error" contract for an empty scene.
                    if instance_count == 0 {
                        return;
                    }
                    ctx.write_buffer(instance_buffer, 0, instance_bytes);

                    let (frustum, view_proj) = crate::render_camera_3d_frustum(world);
                    let mut frustum_planes = [[0.0f32; 4]; 6];
                    for (i, plane) in acacia_core::engine::frustum_planes(&frustum).iter().enumerate() {
                        frustum_planes[i] = [plane.normal.x, plane.normal.y, plane.normal.z, plane.d];
                    }
                    // viewport_size must be the base dims the pyramid was built
                    // from (sample_hiz derives its per-mip offsets from these), and
                    // hiz_mip_count must not exceed the pyramid's actual level count
                    // (the shader clamps the selected mip to hiz_mip_count - 1).
                    let hiz_mip_count = hiz_buffer
                        .map(|b| acacia_render::hiz_mip_count_from_bytes(vp_width, vp_height, b.size()))
                        .unwrap_or(0);
                    let params = CullParamsGpu {
                        frustum_planes,
                        view_proj: view_proj.to_cols_array(),
                        viewport_size: [vp_width as f32, vp_height as f32],
                        instance_count,
                        hiz_mip_count,
                        max_per_batch: multi_batch.map_or(0, |mb| mb.max_per_batch),
                        _padding: [0; 3],
                    };
                    let written = params_stream.write(res.gpu, bytemuck::bytes_of(&params), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    });
                    let Ok(params_buffer) = written else {
                        return;
                    };

                    // Bindings 0-3 are always present; binding 4 (the HiZ pyramid,
                    // read-only storage) is added only on the HiZ path so the
                    // frustum-only layout stays byte-for-byte unchanged and matches
                    // the shader variant compiled without HAS_HIZ.
                    let mut layout_entries = vec![
                        BindGroupLayoutEntry {
                            binding: 0,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        BindGroupLayoutEntry {
                            binding: 1,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        BindGroupLayoutEntry {
                            binding: 2,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: false },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        BindGroupLayoutEntry {
                            binding: 3,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: false },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ];
                    if use_hiz {
                        layout_entries.push(BindGroupLayoutEntry {
                            binding: 4,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        });
                    }
                    let Ok(bind_group_layout) = res.gpu.create_bind_group_layout(
                        &BindGroupLayoutDescriptor::new(layout_entries.to_vec()).with_label("gpu_cull_bgl"),
                    ) else {
                        return;
                    };

                    let mut bind_entries = vec![
                        BindGroupEntry {
                            binding: 0,
                            resource: params_buffer.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: instance_buffer.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 2,
                            resource: indirect_buffer.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 3,
                            resource: visible_buffer.as_entire_binding(),
                        },
                    ];
                    if let Some(hiz) = hiz_buffer {
                        bind_entries.push(BindGroupEntry {
                            binding: 4,
                            resource: hiz.as_entire_binding(),
                        });
                    }
                    let Ok(bind_group) = res.gpu.create_bind_group(&BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("gpu_cull_bg"),
                        layout: &bind_group_layout,
                        entries: &bind_entries,
                    }) else {
                        return;
                    };

                    let Ok(pipeline_layout) = res.gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some("gpu_cull_layout"),
                        bind_group_layouts: &[Some(&bind_group_layout)],
                        immediate_size: 0,
                    }) else {
                        return;
                    };

                    let Some(shader_cache) = world.get_resource::<ShaderVariantCache>() else {
                        return;
                    };
                    let mut defines = BTreeSet::new();
                    if use_hiz {
                        defines.insert("HAS_HIZ".to_string());
                    }
                    if multi_batch.is_some() {
                        defines.insert("MULTI_BATCH".to_string());
                    }
                    let key = VariantKey::new("gpu_cull", defines);
                    let Ok(package) = shader_cache.library().package(&key) else {
                        return;
                    };
                    let Ok(shader_module) = res.gpu.create_shader_module(&ShaderModuleDescriptor {
                        label: Some("gpu_cull_shader"),
                        package,
                    }) else {
                        return;
                    };

                    let Ok(pipeline) = res.gpu.create_compute_pipeline(&ComputePipelineDescriptor {
                        label: Some("gpu_cull_pipeline"),
                        layout: Some(&pipeline_layout),
                        module: &shader_module,
                        entry_point: Some("cs_main"),
                        compilation_options: PipelineCompilationOptions::default(),
                        cache: None,
                    }) else {
                        return;
                    };

                    let workgroups = instance_count.div_ceil(64);

                    let pass = ctx.pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(workgroups, 1, 1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaGpuCullFeature {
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
}

#[cfg(test)]
#[path = "tests/gpu_cull/mod.rs"]
mod tests;
