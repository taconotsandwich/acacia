use acacia_gpu::GpuError;
use acacia_gpu::api::{BindGroup, RenderPass, RenderPipeline};
use acacia_render::RenderResources;

use super::*;
use crate::draw::DrawCommand;

pub(crate) fn crossfades_lit_command(cmd: &DrawCommand) -> bool {
    cmd.crossfade && cmd.instances.is_none()
}

fn draw_builtin_commands(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    commands: &[DrawCommand],
    instances: &BindGroup,
    mut pipeline_for: impl FnMut(&DrawCommand) -> Result<RenderPipeline, GpuError>,
) -> bool {
    let mut all_draws_encoded = true;
    let mut current_pipeline: Option<RenderPipeline> = None;
    for cmd in commands {
        if cmd.pipeline_override.is_some() || cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
            continue;
        }
        let target_pipeline = match pipeline_for(cmd) {
            Ok(pipeline) => pipeline,
            Err(error) => {
                if !matches!(error, GpuError::PipelineNotReady) {
                    tracing::warn!(%error, "forward pipeline unavailable");
                }
                all_draws_encoded = false;
                continue;
            }
        };
        if current_pipeline.as_ref().is_none_or(|p| p != &target_pipeline) {
            pass.set_pipeline(&target_pipeline);
            pass.set_bind_group(2, instances, &[]);
            current_pipeline = Some(target_pipeline);
        }

        let Some(material_bind_group) = cmd.material_bind_group_for(MaterialPassMask::FORWARD) else {
            all_draws_encoded = false;
            continue;
        };
        let Ok(mat_bg) = res.bind_groups.get_group(material_bind_group) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_bind_group(3, mat_bg, &[]);

        let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_vertex_buffer(0, vb.slice(..));

        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);
        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
    }
    all_draws_encoded
}

/// Draw opaque unlit commands directly from [`InstanceTable`] (secondary views).
pub(super) fn draw_unlit_commands(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    pipeline_res: &UnlitPipelineRes,
    commands: &[DrawCommand],
    instances: &BindGroup,
) -> bool {
    draw_builtin_commands(pass, res, commands, instances, |cmd| {
        pipeline_res
            .family(&cmd.shader)?
            .pipeline_for(cmd.alpha_mode, cmd.double_sided)
    })
}

/// Draw opaque lit commands directly from [`InstanceTable`] (secondary views).
pub(super) fn draw_lit_commands(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    lit_pipeline: &LitPipelineRes,
    commands: &[DrawCommand],
    instances: &BindGroup,
) -> bool {
    draw_builtin_commands(pass, res, commands, instances, |cmd| {
        lit_pipeline.pipeline_for_with_crossfade(cmd.alpha_mode, crossfades_lit_command(cmd))
    })
}

/// Draw opaque stylized commands directly from [`InstanceTable`] (secondary views).
pub(super) fn draw_stylized_commands(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    stylized_pipeline: &StylizedPipelineRes,
    commands: &[DrawCommand],
    instances: &BindGroup,
) -> bool {
    draw_builtin_commands(pass, res, commands, instances, |cmd| {
        stylized_pipeline.pipeline_for_with_crossfade(cmd.alpha_mode, cmd.crossfade)
    })
}
