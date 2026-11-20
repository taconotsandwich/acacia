use acacia_ecs::World;
use acacia_gpu::api::{RenderPass, RenderPipeline};
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderResources, RenderTargetSettings};
use acacia_render3d::{IndirectDrawBuffer, RenderPassDispatcher, dispatch_indirect_draws};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawCommand, DrawLists};
use crate::lighting_group::LightingInputs;
use crate::material::MaterialPassMask;
use crate::pbr::{DeferredLightingPipelineRes, PbrPipelineRes};
use crate::scene_color::{SCENE_COLOR_READY, SceneColorTarget};

mod deferred;
mod depth_normal;
mod forward_opaque;
mod gbuffer;
mod transmissive;

pub use deferred::DeferredLightingFeature;
pub(crate) use depth_normal::DepthNormalPrepassFeature;
pub use forward_opaque::ForwardOpaquePbrFeature;
pub use gbuffer::GBufferFeature;
pub use transmissive::ForwardTransmissiveFeature;

/// Draw each of `draws` that its material draws in its pass, with the
/// material's bind group for that pass, through the pipeline `pipeline_for`
/// picks for it, once the groups before the model's are bound. The pipeline
/// is rebound only where the pick changes: across a crossfade or cull-mode
/// boundary.
fn draw_pbr<'a>(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    draws: impl Iterator<Item = (&'a DrawCommand, MaterialPassMask)>,
    pipeline_for: impl Fn(&DrawCommand) -> Result<RenderPipeline, acacia_gpu::GpuError>,
) -> bool {
    let indirect_args = if res.gpu.supports_multi_draw_indirect() {
        world
            .get_resource::<IndirectDrawBuffer>()
            .and_then(|indirect| indirect.gpu_buffer())
            .and_then(|handle| res.buffers.get(handle).ok())
    } else {
        None
    };
    let instance_indices = world
        .get_resource::<DrawLists>()
        .map(|draws| draws.instance_indices())
        .unwrap_or_default();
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
            current_pipeline = Some(pipeline);
        }

        let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
            encoded = false;
            continue;
        };
        pass.set_bind_group(2, model_bg, &[]);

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
        pass.set_index_buffer(ib.slice(..), acacia_gpu::api::IndexFormat::Uint32);

        if let (Some(indirect_buffer), Some(offset)) = (indirect_args, cmd.indirect_args_offset) {
            let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
            dispatch_indirect_draws(
                &mut dispatcher,
                res.gpu.supports_multi_draw_indirect(),
                offset,
                1,
            );
        } else {
            let range = cmd.instances.map_or_else(
                || {
                    let index = instance_indices
                        .get(&cmd.entity_index)
                        .copied()
                        .unwrap_or(0);
                    index..index + 1
                },
                |range| range.first..range.end(),
            );
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, range);
        }
    }
    encoded
}

#[cfg(test)]
#[path = "tests/pbr_features/mod.rs"]
mod tests;
