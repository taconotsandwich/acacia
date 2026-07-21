use acacia_ecs::{GlobalTransform3D, Resource, World};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::camera::{Camera3D, Frustum};
use crate::feature::{PipelineSlot, RenderFeature};
use crate::graph::RenderGraph;
use crate::indirect::DrawIndexedIndirectArgs;
use crate::instance_buffer::InstanceBuffer;

mod shader;

use shader::cull_shader_source_with;
#[cfg(test)]
use shader::{cull_shader_source_guards, CullPhase};
pub use shader::{two_phase_cull_phase1_source, two_phase_cull_phase2_source};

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
                        bind_group_layouts: &[Some(&bind_group_layout)],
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
mod tests;
