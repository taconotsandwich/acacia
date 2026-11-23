use acacia_ecs::World;
use acacia_gpu::api::{RenderPass, RenderPipeline};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath, RenderingPaths};
use acacia_render::{RenderResources, RenderTargetSettings};
use acacia_render3d::InstanceTable;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawCommand, DrawLists};
use crate::lighting_group::{LightingGroups, LightingInputs, LightingVariant};
use crate::material::MaterialPassMask;
use crate::opaque_batches::draw::{CompactBufferIds, ResolvedPipelines, try_draw_opaque_buckets};
use crate::opaque_batches::{BatchPipelineSpec, OpaqueBucket};
use crate::pbr::{DeferredLightingPipelineRes, PbrPass, PbrPipelineRes, PbrSelection, PbrVariantKey};
use crate::scene_color::{SCENE_COLOR_READY, SceneColorTarget};

mod deferred;
mod depth_normal;
mod forward_hiz;
mod forward_opaque;
mod gbuffer;
mod gbuffer_phase2;
mod transmissive;

pub use deferred::AcaciaDeferredLightingFeature;
pub(crate) use depth_normal::AcaciaDepthNormalPrepassFeature;
pub(crate) use forward_hiz::AcaciaForwardHiZFeature;
pub use forward_opaque::AcaciaForwardOpaquePbrFeature;
pub use gbuffer::AcaciaGBufferFeature;
pub(crate) use gbuffer_phase2::{AcaciaGBufferPhase2Feature, AcaciaPhase1DepthCopyFeature};
pub use transmissive::AcaciaForwardTransmissiveFeature;

/// Which PBR pass and cookie mode `draw_pbr_opaque_buckets` resolves pipelines for.
#[derive(Clone, Copy)]
pub(crate) struct PbrBucketPass {
    pub(crate) pass: PbrPass,
    pub(crate) cookies_active: bool,
}

impl PbrBucketPass {
    pub(crate) const fn new(pass: PbrPass, cookies_active: bool) -> Self {
        Self { pass, cookies_active }
    }

    pub(crate) const fn without_cookies(pass: PbrPass) -> Self {
        Self {
            pass,
            cookies_active: false,
        }
    }
}

/// Draw the batches of `buckets` in `bucket_pass`, once group 0 is bound. A
/// program lit in the pass binds its lighting group from `lighting` at group
/// 1. `None` when the frame has no batches.
#[expect(
    clippy::too_many_arguments,
    reason = "a pass's encoder, resources and batches are separate borrows"
)]
pub(crate) fn draw_pbr_opaque_buckets(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    pipeline_res: &PbrPipelineRes,
    bucket_pass: PbrBucketPass,
    lighting: &mut LightingGroups<'_>,
    buffers: Option<CompactBufferIds>,
    buckets: &[OpaqueBucket],
) -> Option<bool> {
    try_draw_opaque_buckets(pass, world, res, buffers, buckets, |spec| match spec {
        BatchPipelineSpec::ShaderGraph { pipeline, .. } => match bucket_pass.pass {
            PbrPass::GBuffer => res.pipelines.get_render(*pipeline).map(ResolvedPipelines::Graph),
            _ => Ok(ResolvedPipelines::Omit),
        },
        BatchPipelineSpec::Pbr {
            crossfade,
            double_sided,
            shader,
        } => {
            let PbrSelection {
                pipeline,
                lighting: variant,
            } = pipeline_res.lookup_for(
                shader,
                PbrVariantKey {
                    pass: bucket_pass.pass,
                    crossfade: *crossfade,
                    double_sided: *double_sided,
                },
                bucket_pass.cookies_active,
            )?;
            let Some(variant) = variant else {
                return Ok(ResolvedPipelines::One(pipeline));
            };
            if bucket_pass.cookies_active
                && let Some(group) = world.get_resource::<crate::lighting_group::LightingGroup>()
            {
                group.log_cookie_budget_drops(res.gpu, bucket_pass.pass == PbrPass::ForwardOpaque, variant);
            }
            let group = lighting
                .get(world, res, variant)
                .cloned()
                .ok_or_else(|| acacia_gpu::GpuError::Command("lighting group unavailable".into()))?;
            Ok(ResolvedPipelines::Lit {
                pipeline,
                variant,
                group,
            })
        }
        _ => Err(acacia_gpu::GpuError::Command("unexpected non-PBR batch spec".into())),
    })
}

/// Draw each of `draws` that its material draws in its pass, with the
/// material's bind group for that pass, through the pipeline `select` picks
/// for it, once group 0 is bound. The pipeline is rebound only where the pick
/// changes: across a program, crossfade or cull-mode boundary. A pick that
/// names a lighting variant binds that variant's group from `lighting` at
/// group 1; a pick without one draws over the group 1 the caller bound.
fn draw_pbr<'a>(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    draws: impl Iterator<Item = (&'a DrawCommand, MaterialPassMask)>,
    lighting: &mut LightingGroups<'_>,
    select: impl Fn(&DrawCommand) -> Result<PbrSelection, acacia_gpu::GpuError>,
) -> bool {
    let Some(table_bg) = instance_table_group(world, res) else {
        return false;
    };
    let mut encoded = true;
    let mut current_pipeline: Option<RenderPipeline> = None;
    let mut current_lighting: Option<LightingVariant> = None;
    for (cmd, pass_mask) in draws {
        if cmd.pipeline_override.is_some() || !cmd.material_passes.contains(pass_mask) {
            continue;
        }

        let PbrSelection {
            pipeline,
            lighting: variant,
        } = match select(cmd) {
            Ok(selection) => selection,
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
        if let Some(variant) = variant
            && current_lighting != Some(variant)
        {
            let Some(group) = lighting.get(world, res, variant) else {
                encoded = false;
                continue;
            };
            pass.set_bind_group(1, group, &[]);
            current_lighting = Some(variant);
        }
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
