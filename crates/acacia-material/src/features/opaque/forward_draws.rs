use acacia_gpu::api::{BindGroup, Buffer, RenderPass};
use acacia_render::RenderResources;

use super::*;
use crate::draw::DrawCommand;

pub(crate) fn skips_unlit_command(static_only: bool, cmd: &DrawCommand) -> bool {
    (static_only && cmd.instances.is_none()) || cmd.material_passes.contains(MaterialPassMask::TRANSPARENT)
}

pub(crate) fn crossfades_lit_command(cmd: &DrawCommand) -> bool {
    cmd.crossfade && cmd.instances.is_none()
}

/// Draw the opaque unlit commands; with `static_only`, only static batches.
pub(super) fn draw_unlit_commands(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    pipeline_res: &UnlitPipelineRes,
    commands: &[DrawCommand],
    instances: &BindGroup,
    indirect_args: Option<&Buffer>,
    static_only: bool,
) -> bool {
    let mut all_draws_encoded = true;
    let mut current_pipeline: Option<acacia_gpu::api::RenderPipeline> = None;
    for cmd in commands {
        if skips_unlit_command(static_only, cmd) {
            continue;
        }
        let target_pipeline = match pipeline_res.pipeline_for(cmd.alpha_mode, cmd.double_sided) {
            Ok(pipeline) => pipeline,
            Err(error) => {
                tracing::warn!(%error, "unlit pipeline unavailable");
                all_draws_encoded = false;
                continue;
            }
        };
        let need_switch = current_pipeline.as_ref().is_none_or(|p| p != &target_pipeline);
        if need_switch {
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

        let vertex_buffer = cmd.vertex_buffer();
        let Ok(vb) = res.buffers.get(vertex_buffer) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_vertex_buffer(0, vb.slice(..));

        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);

        if let (Some(indirect_buffer), Some(offset)) = (indirect_args, cmd.indirect_args_offset) {
            let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
            dispatch_indirect_draws(&mut dispatcher, res.gpu.supports_multi_draw_indirect(), offset, 1);
        } else {
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
        }
    }
    all_draws_encoded
}

pub(super) fn draw_lit_commands(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    lit_pipeline: &LitPipelineRes,
    commands: &[DrawCommand],
    instances: &BindGroup,
    indirect_args: Option<&Buffer>,
) -> bool {
    let mut all_draws_encoded = true;
    let mut current_pipeline: Option<acacia_gpu::api::RenderPipeline> = None;
    for cmd in commands {
        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
            continue;
        }
        // Static batches never crossfade.
        let crossfade = crossfades_lit_command(cmd);
        let target_pipeline = match lit_pipeline.pipeline_for_with_crossfade(cmd.alpha_mode, crossfade) {
            Ok(pipeline) => pipeline,
            Err(error) => {
                tracing::warn!(%error, "lit pipeline unavailable");
                all_draws_encoded = false;
                continue;
            }
        };
        let need_switch = current_pipeline.as_ref().is_none_or(|p| p != &target_pipeline);
        if need_switch {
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

        let vertex_buffer = cmd.vertex_buffer();
        let Ok(vb) = res.buffers.get(vertex_buffer) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_vertex_buffer(0, vb.slice(..));

        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);

        if let (Some(indirect_buffer), Some(offset)) = (indirect_args, cmd.indirect_args_offset) {
            let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
            dispatch_indirect_draws(&mut dispatcher, res.gpu.supports_multi_draw_indirect(), offset, 1);
        } else {
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
        }
    }
    all_draws_encoded
}

pub(super) fn draw_stylized_commands(
    pass: &mut RenderPass<'_>,
    res: &RenderResources<'_>,
    stylized_pipeline: &StylizedPipelineRes,
    commands: &[DrawCommand],
    instances: &BindGroup,
    indirect_args: Option<&Buffer>,
) -> bool {
    let mut all_draws_encoded = true;
    let mut current_pipeline: Option<acacia_gpu::api::RenderPipeline> = None;
    for cmd in commands {
        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
            continue;
        }
        let Ok(target_pipeline) = stylized_pipeline.pipeline_for_with_crossfade(cmd.alpha_mode, cmd.crossfade) else {
            all_draws_encoded = false;
            continue;
        };
        let need_switch = current_pipeline.as_ref().is_none_or(|p| p != &target_pipeline);
        if need_switch {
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

        let vertex_buffer = cmd.vertex_buffer();
        let Ok(vb) = res.buffers.get(vertex_buffer) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_vertex_buffer(0, vb.slice(..));

        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);

        if let (Some(indirect_buffer), Some(offset)) = (indirect_args, cmd.indirect_args_offset) {
            let mut dispatcher = RenderPassDispatcher::new(pass, indirect_buffer);
            dispatch_indirect_draws(&mut dispatcher, res.gpu.supports_multi_draw_indirect(), offset, 1);
        } else {
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
        }
    }
    all_draws_encoded
}
