//! Indirect multi-draw helpers consuming [`OpaqueBatches`] across all opaque passes.

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding,
    RenderPass, RenderPipeline,
};
use acacia_gpu::{GpuBindGroupId, GpuBufferId, GpuError};
use acacia_render::{PassBuilder, RenderResources, VirtualResourceId};
use acacia_render3d::{
    INDIRECT_ARGS_STRIDE, InstanceData, ObjectUniformTable, RenderPassDispatcher, dispatch_indirect_draws,
};

use super::compact::fallback_model_layout;
use super::{
    BatchPipelineSpec, DrawRun, OPAQUE_COMPACTED_INSTANCES_BUFFER, OPAQUE_INDIRECT_ARGS_BUFFER,
    OPAQUE_PHASE2_COMPACTED_INSTANCES_BUFFER, OPAQUE_PHASE2_INDIRECT_ARGS_BUFFER, OpaqueBatch, OpaqueBatches,
    OpaqueBucket,
};
use crate::DefaultMaterialBindGroups;
use crate::lighting_group::LightingVariant;

const INSTANCE_DATA_BYTES: u64 = std::mem::size_of::<InstanceData>() as u64;

/// Graph buffer handles captured at pass-build time for a compacted batch set.
#[derive(Clone, Copy)]
pub(crate) struct CompactBufferIds {
    pub(crate) indirect: VirtualResourceId,
    pub(crate) compacted: VirtualResourceId,
}

/// Declare read dependencies on compacted opaque buffers when compaction is in the graph.
pub(crate) fn declare_opaque_batch_reads(b: &mut PassBuilder<'_>) -> Option<CompactBufferIds> {
    if b.has_resource(OPAQUE_INDIRECT_ARGS_BUFFER) && b.has_resource(OPAQUE_COMPACTED_INSTANCES_BUFFER) {
        Some(CompactBufferIds {
            indirect: b.read_buffer(OPAQUE_INDIRECT_ARGS_BUFFER),
            compacted: b.read_buffer(OPAQUE_COMPACTED_INSTANCES_BUFFER),
        })
    } else {
        None
    }
}

/// Declare read dependencies on phase-2 compacted opaque buffers when present in the graph.
pub(crate) fn declare_opaque_phase2_reads(b: &mut PassBuilder<'_>) -> Option<CompactBufferIds> {
    if b.has_resource(OPAQUE_PHASE2_INDIRECT_ARGS_BUFFER) && b.has_resource(OPAQUE_PHASE2_COMPACTED_INSTANCES_BUFFER) {
        Some(CompactBufferIds {
            indirect: b.read_buffer(OPAQUE_PHASE2_INDIRECT_ARGS_BUFFER),
            compacted: b.read_buffer(OPAQUE_PHASE2_COMPACTED_INSTANCES_BUFFER),
        })
    } else {
        None
    }
}

/// Resolve a buffer produced earlier in the current render graph execution.
pub(crate) fn graph_buffer<'a>(res: &'a RenderResources<'_>, id: VirtualResourceId) -> Option<&'a Buffer> {
    let handle = res.allocations.buffer_handle(id)?;
    res.buffers.get(handle).ok()
}

/// Compute `(byte_offset, byte_size)` for binding one batch's compacted instance slice.
pub(crate) fn slice_binding_range(batch: &OpaqueBatch) -> (u64, u64) {
    let byte_offset = u64::from(batch.compact_offset) * INSTANCE_DATA_BYTES;
    let byte_size = u64::from(batch.max_instances).max(1) * INSTANCE_DATA_BYTES;
    (byte_offset, byte_size)
}

/// Pipeline resolution target returned by pass-specific callbacks for one [`BatchPipelineSpec`].
pub(crate) enum ResolvedPipelines {
    One(RenderPipeline),
    /// A pipeline and the lighting group its layout binds at group 1.
    Lit {
        pipeline: RenderPipeline,
        variant: LightingVariant,
        group: BindGroup,
    },
    Graph(RenderPipeline),
    Omit,
    Many(Vec<RenderPipeline>),
}

/// Draw recording target abstracted so batch state deduplication and fallback loops run on host.
pub(crate) trait OpaqueDrawTarget {
    type Pipeline: PartialEq + Clone;
    fn bind_whole_model(&mut self) -> bool;
    fn resolve_pipelines(&mut self, spec: &BatchPipelineSpec) -> Result<Option<Vec<Self::Pipeline>>, GpuError>;
    fn set_material(&mut self, bg: GpuBindGroupId) -> bool;
    fn set_vertex_buffer(&mut self, vb: GpuBufferId) -> bool;
    fn set_index_buffer(&mut self, ib: GpuBufferId) -> bool;
    fn set_pipeline(&mut self, pipeline: &Self::Pipeline);
    fn draw_run_indirect(&mut self, run: &DrawRun);
    fn draw_batch_slice(&mut self, batch_idx: u32, batch: &OpaqueBatch) -> bool;
}

/// Drive opaque batch draw commands with state deduplication across `buckets`.
pub(crate) fn drive_opaque_buckets<T: OpaqueDrawTarget>(
    target: &mut T,
    batches: &OpaqueBatches,
    buckets: &[OpaqueBucket],
) -> bool {
    let whole_model = batches.supports_indirect_first_instance();
    if whole_model && !target.bind_whole_model() {
        return false;
    }

    let mut encoded = true;
    let mut current_pipeline: Option<T::Pipeline> = None;
    let mut current_material: Option<GpuBindGroupId> = None;
    let mut current_vb: Option<GpuBufferId> = None;
    let mut current_ib: Option<GpuBufferId> = None;

    for &bucket in buckets {
        for run in batches.runs_for(bucket) {
            encoded &= drive_opaque_run(
                target,
                batches.batches(),
                run,
                whole_model,
                &mut current_pipeline,
                &mut current_material,
                &mut current_vb,
                &mut current_ib,
            );
        }
    }

    encoded
}

#[allow(clippy::too_many_arguments)]
fn drive_opaque_run<T: OpaqueDrawTarget>(
    target: &mut T,
    all_batches: &[OpaqueBatch],
    run: &DrawRun,
    whole_model: bool,
    current_pipeline: &mut Option<T::Pipeline>,
    current_material: &mut Option<GpuBindGroupId>,
    current_vb: &mut Option<GpuBufferId>,
    current_ib: &mut Option<GpuBufferId>,
) -> bool {
    let pipelines = match target.resolve_pipelines(&run.pipeline) {
        Ok(Some(list)) => list,
        Ok(None) => return true,
        Err(GpuError::PipelineNotReady) => return false,
        Err(error) => {
            tracing::warn!(%error, "opaque batch pipeline lookup failed");
            return false;
        }
    };
    if pipelines.is_empty() {
        return false;
    }

    if *current_material != Some(run.material_bind_group) {
        if !target.set_material(run.material_bind_group) {
            return false;
        }
        *current_material = Some(run.material_bind_group);
    }
    if *current_vb != Some(run.vertex_buffer) {
        if !target.set_vertex_buffer(run.vertex_buffer) {
            return false;
        }
        *current_vb = Some(run.vertex_buffer);
    }
    if *current_ib != Some(run.index_buffer) {
        if !target.set_index_buffer(run.index_buffer) {
            return false;
        }
        *current_ib = Some(run.index_buffer);
    }

    let mut ok = true;
    for pipeline in &pipelines {
        if current_pipeline.as_ref() != Some(pipeline) {
            target.set_pipeline(pipeline);
            *current_pipeline = Some(pipeline.clone());
        }
        if whole_model {
            target.draw_run_indirect(run);
        } else {
            let end = run.first_batch + run.batch_count;
            for batch_idx in run.first_batch..end {
                ok &= target.draw_batch_slice(batch_idx, &all_batches[batch_idx as usize]);
            }
        }
    }
    ok
}

struct RenderPassOpaqueTarget<'a, 'encoder, F> {
    pass: &'a mut RenderPass<'encoder>,
    res: &'a RenderResources<'a>,
    indirect_buf: &'a Buffer,
    compacted_buf: &'a Buffer,
    override_buf: &'a Buffer,
    model_layout: &'a BindGroupLayout,
    multi_draw: bool,
    graph_empty: Option<GpuBindGroupId>,
    bound_lighting: Option<LightingVariant>,
    resolve_pipeline: F,
}

impl<F> OpaqueDrawTarget for RenderPassOpaqueTarget<'_, '_, F>
where
    F: FnMut(&BatchPipelineSpec) -> Result<ResolvedPipelines, GpuError>,
{
    type Pipeline = RenderPipeline;

    fn bind_whole_model(&mut self) -> bool {
        let Ok(bg) = self.res.gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("opaque_compacted_instances_bg"),
            layout: self.model_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.override_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: self.compacted_buf.as_entire_binding(),
                },
            ],
        }) else {
            return false;
        };
        self.pass.set_bind_group(2, &bg, &[]);
        true
    }

    fn resolve_pipelines(&mut self, spec: &BatchPipelineSpec) -> Result<Option<Vec<Self::Pipeline>>, GpuError> {
        match (self.resolve_pipeline)(spec)? {
            ResolvedPipelines::One(pipeline) => Ok(Some(vec![pipeline])),
            ResolvedPipelines::Lit {
                pipeline,
                variant,
                group,
            } => {
                if self.bound_lighting != Some(variant) {
                    self.pass.set_bind_group(1, &group, &[]);
                    self.bound_lighting = Some(variant);
                }
                Ok(Some(vec![pipeline]))
            }
            ResolvedPipelines::Many(list) => Ok(Some(list)),
            ResolvedPipelines::Omit => Ok(None),
            ResolvedPipelines::Graph(pipeline) => {
                // Graph runs sort after built-ins in the unlit and G-buffer buckets.
                let id = self
                    .graph_empty
                    .ok_or_else(|| GpuError::Command("missing graph scene group".into()))?;
                self.pass.set_bind_group(1, self.res.bind_groups.get_group(id)?, &[]);
                self.bound_lighting = None;
                Ok(Some(vec![pipeline]))
            }
        }
    }

    fn set_material(&mut self, bg: GpuBindGroupId) -> bool {
        let Ok(mat_bg) = self.res.bind_groups.get_group(bg) else {
            return false;
        };
        self.pass.set_bind_group(3, mat_bg, &[]);
        true
    }

    fn set_vertex_buffer(&mut self, vb: GpuBufferId) -> bool {
        let Ok(buf) = self.res.buffers.get(vb) else {
            return false;
        };
        self.pass.set_vertex_buffer(0, buf.slice(..));
        true
    }

    fn set_index_buffer(&mut self, ib: GpuBufferId) -> bool {
        let Ok(buf) = self.res.buffers.get(ib) else {
            return false;
        };
        self.pass
            .set_index_buffer(buf.slice(..), acacia_rhi::IndexFormat::Uint32);
        true
    }

    fn set_pipeline(&mut self, pipeline: &Self::Pipeline) {
        self.pass.set_pipeline(pipeline);
    }

    fn draw_run_indirect(&mut self, run: &DrawRun) {
        let mut dispatcher = RenderPassDispatcher::new(self.pass, self.indirect_buf);
        let offset = u64::from(run.first_batch) * INDIRECT_ARGS_STRIDE;
        dispatch_indirect_draws(&mut dispatcher, self.multi_draw, offset, run.batch_count);
    }

    fn draw_batch_slice(&mut self, batch_idx: u32, batch: &OpaqueBatch) -> bool {
        let (byte_offset, byte_size) = slice_binding_range(batch);
        let Ok(slice_bg) = self.res.gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("opaque_compacted_slice_bg"),
            layout: self.model_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.override_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: self.compacted_buf,
                        offset: byte_offset,
                        size: Some(byte_size),
                    }),
                },
            ],
        }) else {
            return false;
        };
        self.pass.set_bind_group(2, &slice_bg, &[]);
        self.pass
            .draw_indexed_indirect(self.indirect_buf, u64::from(batch_idx) * INDIRECT_ARGS_STRIDE);
        true
    }
}

/// Resolve the GPU override uniform buffer for `@group(2) @binding(0)`,
/// falling back to `fallback` when no uniform overrides have been uploaded.
pub(crate) fn object_override_buffer<'a>(
    world: &World,
    res: &'a RenderResources<'a>,
    fallback: &'a Buffer,
) -> &'a Buffer {
    world
        .get_resource::<ObjectUniformTable>()
        .and_then(|table| table.gpu_buffer())
        .and_then(|id| res.buffers.get(id).ok())
        .unwrap_or(fallback)
}

/// Draw `buckets` from compacted [`OpaqueBatches`] when present in both world and graph.
///
/// Returns `None` when the current frame/pass runs outside GPU compaction
/// (secondary cameras, probe captures, or isolated unit tests).
pub(crate) fn try_draw_opaque_buckets<F>(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    buffers: Option<CompactBufferIds>,
    buckets: &[OpaqueBucket],
    resolve_pipeline: F,
) -> Option<bool>
where
    F: FnMut(&BatchPipelineSpec) -> Result<ResolvedPipelines, GpuError>,
{
    let buffers = buffers?;
    let batches = world.get_resource::<OpaqueBatches>()?;
    if batches.is_empty() {
        return None;
    }
    let indirect_buf = graph_buffer(res, buffers.indirect)?;
    let compacted_buf = graph_buffer(res, buffers.compacted)?;

    let owned_layout;
    let model_layout = match world
        .get_resource::<DefaultMaterialBindGroups>()
        .and_then(|defaults| res.bind_groups.get_layout(defaults.model_layout).ok())
    {
        Some(layout) => layout,
        None => {
            owned_layout = match fallback_model_layout(res.gpu) {
                Ok(layout) => layout,
                Err(_) => return Some(false),
            };
            &owned_layout
        }
    };

    let override_buf = object_override_buffer(world, res, compacted_buf);
    let mut target = RenderPassOpaqueTarget {
        graph_empty: world.get_resource::<DefaultMaterialBindGroups>().map(|g| g.empty),
        bound_lighting: None,
        pass,
        res,
        indirect_buf,
        compacted_buf,
        override_buf,
        model_layout,
        multi_draw: res.gpu.supports_multi_draw_indirect(),
        resolve_pipeline,
    };
    Some(drive_opaque_buckets(&mut target, &batches, buckets))
}

/// Draw recording target for rigid object-motion passes consuming compacted [`OpaqueBatches`].
pub(crate) trait RigidMotionTarget {
    fn bind_whole_instances(&mut self) -> bool;
    fn set_pipeline(&mut self, double_sided: bool) -> bool;
    fn set_vertex_buffer(&mut self, vb: GpuBufferId) -> bool;
    fn set_index_buffer(&mut self, ib: GpuBufferId) -> bool;
    fn draw_run_indirect(&mut self, run: &DrawRun);
    fn draw_batch_slice(&mut self, batch_idx: u32, batch: &OpaqueBatch) -> bool;
}

/// Drive rigid object-motion indirect draws across `buckets`, skipping static and deformed runs.
pub(crate) fn drive_rigid_motion_buckets<T: RigidMotionTarget>(
    target: &mut T,
    batches: &OpaqueBatches,
    buckets: &[OpaqueBucket],
) -> bool {
    let whole_model = batches.supports_indirect_first_instance();
    let mut whole_bound = false;
    let mut encoded = true;
    let mut current_double_sided: Option<bool> = None;
    let mut current_vb: Option<GpuBufferId> = None;
    let mut current_ib: Option<GpuBufferId> = None;

    for &bucket in buckets {
        for run in batches.runs_for(bucket) {
            if run.deformed {
                continue;
            }
            if whole_model && !whole_bound {
                if !target.bind_whole_instances() {
                    return false;
                }
                whole_bound = true;
            }
            let double_sided = run.pipeline.double_sided();
            if current_double_sided != Some(double_sided) {
                if !target.set_pipeline(double_sided) {
                    encoded = false;
                    continue;
                }
                current_double_sided = Some(double_sided);
            }
            if current_vb != Some(run.vertex_buffer) {
                if !target.set_vertex_buffer(run.vertex_buffer) {
                    encoded = false;
                    continue;
                }
                current_vb = Some(run.vertex_buffer);
            }
            if current_ib != Some(run.index_buffer) {
                if !target.set_index_buffer(run.index_buffer) {
                    encoded = false;
                    continue;
                }
                current_ib = Some(run.index_buffer);
            }
            if whole_model {
                target.draw_run_indirect(run);
            } else {
                let end = run.first_batch + run.batch_count;
                for batch_idx in run.first_batch..end {
                    encoded &= target.draw_batch_slice(batch_idx, &batches.batches()[batch_idx as usize]);
                }
            }
        }
    }

    encoded
}

struct RenderPassRigidMotionTarget<'a, 'encoder, F> {
    pass: &'a mut RenderPass<'encoder>,
    res: &'a RenderResources<'a>,
    indirect_buf: &'a Buffer,
    compacted_buf: &'a Buffer,
    model_layout: &'a BindGroupLayout,
    multi_draw: bool,
    resolve_pipeline: F,
}

impl<F> RigidMotionTarget for RenderPassRigidMotionTarget<'_, '_, F>
where
    F: FnMut(bool) -> Result<RenderPipeline, GpuError>,
{
    fn bind_whole_instances(&mut self) -> bool {
        let Ok(bg) = self.res.gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("object_motion_compacted_instances_bg"),
            layout: self.model_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.compacted_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: self.compacted_buf.as_entire_binding(),
                },
            ],
        }) else {
            return false;
        };
        self.pass.set_bind_group(1, &bg, &[]);
        true
    }

    fn set_pipeline(&mut self, double_sided: bool) -> bool {
        match (self.resolve_pipeline)(double_sided) {
            Ok(pipeline) => {
                self.pass.set_pipeline(&pipeline);
                true
            }
            Err(GpuError::PipelineNotReady) => false,
            Err(error) => {
                tracing::warn!(%error, "object motion pipeline unavailable");
                false
            }
        }
    }

    fn set_vertex_buffer(&mut self, vb: GpuBufferId) -> bool {
        let Ok(buf) = self.res.buffers.get(vb) else {
            return false;
        };
        self.pass.set_vertex_buffer(0, buf.slice(..));
        true
    }

    fn set_index_buffer(&mut self, ib: GpuBufferId) -> bool {
        let Ok(buf) = self.res.buffers.get(ib) else {
            return false;
        };
        self.pass
            .set_index_buffer(buf.slice(..), acacia_rhi::IndexFormat::Uint32);
        true
    }

    fn draw_run_indirect(&mut self, run: &DrawRun) {
        let mut dispatcher = RenderPassDispatcher::new(self.pass, self.indirect_buf);
        let offset = u64::from(run.first_batch) * INDIRECT_ARGS_STRIDE;
        dispatch_indirect_draws(&mut dispatcher, self.multi_draw, offset, run.batch_count);
    }

    fn draw_batch_slice(&mut self, batch_idx: u32, batch: &OpaqueBatch) -> bool {
        let (byte_offset, byte_size) = slice_binding_range(batch);
        let Ok(slice_bg) = self.res.gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("object_motion_compacted_slice_bg"),
            layout: self.model_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.compacted_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: self.compacted_buf,
                        offset: byte_offset,
                        size: Some(byte_size),
                    }),
                },
            ],
        }) else {
            return false;
        };
        self.pass.set_bind_group(1, &slice_bg, &[]);
        self.pass
            .draw_indexed_indirect(self.indirect_buf, u64::from(batch_idx) * INDIRECT_ARGS_STRIDE);
        true
    }
}

/// Draw rigid object-motion batches from compacted [`OpaqueBatches`] when present
/// in both world and render graph. Returns `None` when running without GPU compaction.
pub(crate) fn try_draw_rigid_motion_batches<F>(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    buffers: Option<CompactBufferIds>,
    buckets: &[OpaqueBucket],
    resolve_pipeline: F,
) -> Option<bool>
where
    F: FnMut(bool) -> Result<RenderPipeline, GpuError>,
{
    let buffers = buffers?;
    let batches = world.get_resource::<OpaqueBatches>()?;
    if batches.is_empty() {
        return None;
    }
    let indirect_buf = graph_buffer(res, buffers.indirect)?;
    let compacted_buf = graph_buffer(res, buffers.compacted)?;

    let owned_layout;
    let model_layout = match world
        .get_resource::<DefaultMaterialBindGroups>()
        .and_then(|defaults| res.bind_groups.get_layout(defaults.model_layout).ok())
    {
        Some(layout) => layout,
        None => {
            owned_layout = match fallback_model_layout(res.gpu) {
                Ok(layout) => layout,
                Err(_) => return Some(false),
            };
            &owned_layout
        }
    };

    let mut target = RenderPassRigidMotionTarget {
        pass,
        res,
        indirect_buf,
        compacted_buf,
        model_layout,
        multi_draw: res.gpu.supports_multi_draw_indirect(),
        resolve_pipeline,
    };
    Some(drive_rigid_motion_buckets(&mut target, &batches, buckets))
}

/// Draw GPU-culled shadow caster batches from `OpaqueBucket::Shadow`, selecting
/// `two_sided_pipeline` for two-sided caster runs and `culled_pipeline` otherwise,
/// binding compacted instance data at group 1.
pub(crate) fn draw_shadow_batches(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    culled_pipeline: &RenderPipeline,
    two_sided_pipeline: &RenderPipeline,
    model_layout: &BindGroupLayout,
    batches: &OpaqueBatches,
    buffers: CompactBufferIds,
) {
    let (Some(indirect_buf), Some(compacted_buf)) = (
        graph_buffer(res, buffers.indirect),
        graph_buffer(res, buffers.compacted),
    ) else {
        return;
    };
    let mut target = RenderPassRigidMotionTarget {
        pass,
        res,
        indirect_buf,
        compacted_buf,
        model_layout,
        multi_draw: res.gpu.supports_multi_draw_indirect(),
        resolve_pipeline: |two_sided| Ok(if two_sided { two_sided_pipeline } else { culled_pipeline }.clone()),
    };
    let _ = drive_rigid_motion_buckets(&mut target, batches, &[super::builder::SHADOW_BATCH_BUCKET]);
}
