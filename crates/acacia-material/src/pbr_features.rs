use acacia_ecs::World;
use acacia_gpu::api::{RenderPass, RenderPipeline};
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderResources, RenderTargetSettings};
use acacia_render3d::InstanceTable;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawCommand, DrawLists};
use crate::lighting_group::LightingInputs;
use crate::material::MaterialPassMask;
use crate::opaque_batches::draw::{ResolvedPipelines, try_draw_opaque_buckets, try_draw_opaque_buckets_from};
use crate::opaque_batches::{BatchPipelineSpec, OpaqueBucket};
use crate::pbr::{DeferredLightingPipelineRes, PbrPass, PbrPipelineRes, PbrVariantKey};
use crate::scene_color::{SCENE_COLOR_READY, SceneColorTarget};

mod deferred;
mod depth_normal;
mod forward_hiz;
mod forward_opaque;
mod gbuffer;
mod gbuffer_phase2;
mod transmissive;

pub use deferred::DeferredLightingFeature;
pub(crate) use depth_normal::DepthNormalPrepassFeature;
pub(crate) use forward_hiz::ForwardHiZFeature;
pub use forward_opaque::ForwardOpaquePbrFeature;
pub use gbuffer::GBufferFeature;
pub(crate) use gbuffer_phase2::{GBufferPhase2Feature, Phase1DepthCopyFeature};
pub use transmissive::ForwardTransmissiveFeature;

/// Draw each of `draws` that its material draws in its pass, with the
/// material's bind group for that pass, through the pipeline `pipeline_for`
/// picks for it, once the groups before the model's are bound. The pipeline
/// is rebound only where the pick changes: across a crossfade or cull-mode
/// boundary.
pub(crate) fn draw_pbr_opaque_buckets(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    pipeline_res: &PbrPipelineRes,
    pbr_pass: PbrPass,
    buckets: &[OpaqueBucket],
) -> Option<bool> {
    try_draw_opaque_buckets(pass, world, res, buckets, |spec| match spec {
        BatchPipelineSpec::Pbr {
            crossfade,
            double_sided,
        } => pipeline_res
            .lookup(PbrVariantKey {
                pass: pbr_pass,
                crossfade: *crossfade,
                double_sided: *double_sided,
            })
            .map(ResolvedPipelines::One),
        _ => Err(acacia_gpu::GpuError::Command("unexpected non-PBR batch spec".into())),
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_pbr_opaque_buckets_from(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    pipeline_res: &PbrPipelineRes,
    pbr_pass: PbrPass,
    indirect_name: &str,
    compacted_name: &str,
    buckets: &[OpaqueBucket],
) -> Option<bool> {
    try_draw_opaque_buckets_from(
        pass,
        world,
        res,
        indirect_name,
        compacted_name,
        buckets,
        |spec| match spec {
            BatchPipelineSpec::Pbr {
                crossfade,
                double_sided,
            } => pipeline_res
                .lookup(PbrVariantKey {
                    pass: pbr_pass,
                    crossfade: *crossfade,
                    double_sided: *double_sided,
                })
                .map(ResolvedPipelines::One),
            _ => Err(acacia_gpu::GpuError::Command("unexpected non-PBR batch spec".into())),
        },
    )
}

fn draw_pbr<'a>(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    draws: impl Iterator<Item = (&'a DrawCommand, MaterialPassMask)>,
    pipeline_for: impl Fn(&DrawCommand) -> Result<RenderPipeline, acacia_gpu::GpuError>,
) -> bool {
    let Some(table_bg) = instance_table_group(world, res) else {
        return false;
    };
    let mut encoded = true;
    let mut current_pipeline: Option<RenderPipeline> = None;
    for (cmd, pass_mask) in draws {
        if !cmd.material_passes.contains(pass_mask) {
            continue;
        }

        let pipeline = match pipeline_for(cmd) {
            Ok(pipeline) => pipeline,
            Err(acacia_gpu::GpuError::PipelineNotReady) => {
                encoded = false;
                continue;
            }
            Err(error) => {
                tracing::warn!("pbr: pipeline lookup failed: {error}");
                encoded = false;
                continue;
            }
        };
        if current_pipeline.as_ref() != Some(&pipeline) {
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(2, table_bg, &[]);
            current_pipeline = Some(pipeline);
        }

        let Some(material_bind_group) = cmd.material_bind_group_for(pass_mask) else {
            encoded = false;
            continue;
        };
        let Ok(mat_bg) = res.bind_groups.get_group(material_bind_group) else {
            encoded = false;
            continue;
        };
        pass.set_bind_group(3, mat_bg, &[]);

        let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
            encoded = false;
            continue;
        };
        pass.set_vertex_buffer(0, vb.slice(..));

        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
            encoded = false;
            continue;
        };
        pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);

        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
    }
    encoded
}

/// The instance table's bind group, which every mesh draw binds at its
/// model group.
pub(crate) fn instance_table_group<'a>(
    world: &World,
    res: &'a RenderResources<'_>,
) -> Option<&'a acacia_gpu::api::BindGroup> {
    let handle = world.get_resource::<InstanceTable>()?.bind_group()?;
    res.bind_groups.get_group(handle).ok()
}

#[cfg(test)]
#[path = "tests/pbr_features/mod.rs"]
mod tests;
