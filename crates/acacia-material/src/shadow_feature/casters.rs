use std::ops::Range;
use std::sync::Arc;

use acacia_gpu::GpuBindGroupId;
use acacia_render3d::{GpuMesh, MeshPool};

use super::*;
use crate::draw::DrawCommand;
use crate::material::AlphaMode;
use crate::opaque_batches::builder::{
    OpaqueSourceEntry, SHADOW_BATCH_BUCKET, SHADOW_BATCH_PIPELINE, SHADOW_BATCH_TWO_SIDED_PIPELINE,
    build_shadow_batch_plan, resolve_mesh_binding,
};
use crate::opaque_batches::{ALWAYS_VISIBLE_SENTINEL, KEEP_GI_SENTINEL, OpaqueBatches};

/// Geometry eligible for light views, retained for the whole frame. Camera
/// collection and its indirect argument buffers may change between outputs.
#[derive(Default)]
pub struct ShadowCasters {
    draws: Vec<ShadowCaster>,
    plan: Option<Arc<OpaqueBatches>>,
}

impl Resource for ShadowCasters {}

struct ShadowCaster {
    gpu_mesh: GpuMesh,
    vertex_buffer_override: Option<GpuBufferId>,
    /// The caster's instance table slots.
    instances: Range<u32>,
    /// True when the caster disables face culling (`ShadowCastingMode::TwoSided`
    /// or a double-sided material).
    two_sided: bool,
}

impl ShadowCasters {
    pub(crate) fn clear(&mut self) {
        self.draws.clear();
        self.plan = None;
    }

    pub(crate) fn capture(&mut self, command: &DrawCommand) {
        // Forward and transmissive built-ins declare their depth policy with
        // SHADOW. Alpha-blended surfaces do not cast opaque map shadows.
        // Authored surface pipelines have no compiled light-view phase and
        // never enter this built-in geometry path.
        if !acacia_core::engine::shadow_casting_mode_casts_shadows(command.shadow_casting_mode)
            || !command.material_passes.contains(MaterialPassMask::SHADOW)
            || matches!(command.alpha_mode, AlphaMode::Blend)
        {
            return;
        }
        let two_sided =
            acacia_core::engine::shadow_casting_mode_is_two_sided(command.shadow_casting_mode) || command.double_sided;
        self.draws.push(ShadowCaster {
            gpu_mesh: command.gpu_mesh.clone(),
            vertex_buffer_override: command.vertex_buffer_override,
            instances: command.instance_range(),
            two_sided,
        });
        self.plan = None;
    }

    pub(crate) fn ensure_pool_spans(&self, pool: &mut MeshPool, buffers: &BufferStore) {
        for caster in &self.draws {
            if caster.vertex_buffer_override.is_none() {
                let _ = pool.ensure_vertices(caster.gpu_mesh.vertex_buffer, caster.gpu_mesh.vertex_count, buffers);
            }
            let _ = pool.ensure_indices(caster.gpu_mesh.index_buffer, caster.gpu_mesh.index_count, buffers);
        }
    }

    pub(crate) fn finalize_with_pool(
        &mut self,
        pool: &mut MeshPool,
        buffers: &BufferStore,
        supports_indirect_first_instance: bool,
        min_storage_align: u32,
    ) {
        let sources: Vec<OpaqueSourceEntry> = self
            .draws
            .iter()
            .map(|caster| {
                let mesh = resolve_mesh_binding(pool, buffers, caster.vertex_buffer_override, &caster.gpu_mesh);
                OpaqueSourceEntry {
                    bucket: SHADOW_BATCH_BUCKET,
                    pipeline: if caster.two_sided {
                        SHADOW_BATCH_TWO_SIDED_PIPELINE
                    } else {
                        SHADOW_BATCH_PIPELINE
                    },
                    deformed: false,
                    material_bind_group: GpuBindGroupId::PLACEHOLDER,
                    mesh_kind: mesh.mesh_kind,
                    vertex_buffer: mesh.vertex_buffer,
                    index_buffer: mesh.index_buffer,
                    first_index: mesh.first_index,
                    base_vertex: mesh.base_vertex,
                    index_count: caster.gpu_mesh.index_count,
                    table_slot: caster.instances.start,
                    instance_count: caster.instances.end.saturating_sub(caster.instances.start),
                    visibility_index: ALWAYS_VISIBLE_SENTINEL,
                    gi_override: KEEP_GI_SENTINEL,
                }
            })
            .collect();
        let plan = build_shadow_batch_plan(sources, supports_indirect_first_instance, min_storage_align);
        self.plan = (!plan.is_empty()).then(|| Arc::new(plan));
    }

    /// Return the finalized GPU batch plan, or build one on demand from raw buffers.
    pub(crate) fn plan_for(&self, gpu: Option<&GpuDevice>) -> Option<Arc<OpaqueBatches>> {
        if let Some(plan) = &self.plan {
            return (!plan.is_empty()).then(|| Arc::clone(plan));
        }
        if self.draws.is_empty() {
            return None;
        }
        let (supports_first_instance, min_storage_align) = match gpu {
            Some(gpu) => (
                acacia_render3d::supports_indirect_first_instance(gpu),
                gpu.limits().min_storage_buffer_offset_alignment,
            ),
            None => (true, 256),
        };
        let sources: Vec<OpaqueSourceEntry> = self
            .draws
            .iter()
            .map(|caster| OpaqueSourceEntry {
                bucket: SHADOW_BATCH_BUCKET,
                pipeline: if caster.two_sided {
                    SHADOW_BATCH_TWO_SIDED_PIPELINE
                } else {
                    SHADOW_BATCH_PIPELINE
                },
                deformed: false,
                material_bind_group: GpuBindGroupId::PLACEHOLDER,
                mesh_kind: u8::from(caster.vertex_buffer_override.is_some()),
                vertex_buffer: caster.vertex_buffer_override.unwrap_or(caster.gpu_mesh.vertex_buffer),
                index_buffer: caster.gpu_mesh.index_buffer,
                first_index: 0,
                base_vertex: 0,
                index_count: caster.gpu_mesh.index_count,
                table_slot: caster.instances.start,
                instance_count: caster.instances.end.saturating_sub(caster.instances.start),
                visibility_index: ALWAYS_VISIBLE_SENTINEL,
                gi_override: KEEP_GI_SENTINEL,
            })
            .collect();
        let plan = build_shadow_batch_plan(sources, supports_first_instance, min_storage_align);
        (!plan.is_empty()).then(|| Arc::new(plan))
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.draws.is_empty()
    }
}

pub(super) fn draw_culled_shadow_casters(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    res: &RenderResources<'_>,
    culled_pipeline: &acacia_gpu::api::RenderPipeline,
    two_sided_pipeline: &acacia_gpu::api::RenderPipeline,
    shadow_pipeline: &ShadowDepthPipelineRes,
    plan: &OpaqueBatches,
    buffers: crate::opaque_batches::draw::CompactBufferIds,
) {
    let Ok(model_layout) = res.bind_groups.get_layout(shadow_pipeline.model_bg_layout) else {
        return;
    };
    crate::opaque_batches::draw::draw_shadow_batches(
        pass,
        res,
        culled_pipeline,
        two_sided_pipeline,
        model_layout,
        plan,
        buffers,
    );
}
