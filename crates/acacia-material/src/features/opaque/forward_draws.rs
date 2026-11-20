use acacia_gpu::api::{Buffer, RenderPass};
use acacia_render::RenderResources;

use super::*;
use crate::draw::DrawCommand;

pub(super) fn draw_unlit_commands(
    pass: &mut RenderPass<'_>,
    world: &World,
    res: &RenderResources<'_>,
    pipeline_res: &UnlitPipelineRes,
    commands: &[DrawCommand],
    indirect_args: Option<&Buffer>,
    gpu_driven: bool,
) -> bool {
    let mut all_draws_encoded = true;
    let mut current_pipeline: Option<acacia_gpu::api::RenderPipeline> = None;
    for cmd in commands {
        if gpu_driven
            && world
                .get_resource::<crate::gpu_driven_unlit::UnlitGpuDrivenState>()
                .is_none()
            && cmd.instances.is_none()
        {
            continue;
        }
        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
            continue;
        }
        let target_pipeline = if cmd.instances.is_some() {
            let Ok(Some(pipeline)) =
                pipeline_res.static_pipeline_for(cmd.alpha_mode, cmd.double_sided)
            else {
                all_draws_encoded = false;
                continue;
            };
            pipeline
        } else {
            match pipeline_res.pipeline_for(cmd.alpha_mode, cmd.double_sided) {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    tracing::warn!(%error, "unlit pipeline unavailable");
                    all_draws_encoded = false;
                    continue;
                }
            }
        };
        let need_switch = current_pipeline
            .as_ref()
            .is_none_or(|p| p != &target_pipeline);
        if need_switch {
            pass.set_pipeline(&target_pipeline);
            current_pipeline = Some(target_pipeline);
        }

        let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_bind_group(2, model_bg, &[]);

        let Some(material_bind_group) = cmd.material_bind_group_for(MaterialPassMask::FORWARD)
        else {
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
    indirect_args: Option<&Buffer>,
) -> bool {
    let mut all_draws_encoded = true;
    let mut current_pipeline: Option<acacia_gpu::api::RenderPipeline> = None;
    for cmd in commands {
        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
            continue;
        }
        let target_pipeline = if cmd.instances.is_some() {
            let Ok(Some(pipeline)) = lit_pipeline.static_pipeline_for(cmd.alpha_mode) else {
                all_draws_encoded = false;
                continue;
            };
            pipeline
        } else {
            match lit_pipeline.pipeline_for_with_crossfade(cmd.alpha_mode, cmd.crossfade) {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    tracing::warn!(%error, "lit pipeline unavailable");
                    all_draws_encoded = false;
                    continue;
                }
            }
        };
        let need_switch = current_pipeline
            .as_ref()
            .is_none_or(|p| p != &target_pipeline);
        if need_switch {
            pass.set_pipeline(&target_pipeline);
            current_pipeline = Some(target_pipeline);
        }

        let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_bind_group(2, model_bg, &[]);

        let Some(material_bind_group) = cmd.material_bind_group_for(MaterialPassMask::FORWARD)
        else {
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
    indirect_args: Option<&Buffer>,
) -> bool {
    let mut all_draws_encoded = true;
    let mut current_pipeline: Option<acacia_gpu::api::RenderPipeline> = None;
    for cmd in commands {
        if cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) {
            continue;
        }
        let Ok(target_pipeline) =
            stylized_pipeline.pipeline_for_with_crossfade(cmd.alpha_mode, cmd.crossfade)
        else {
            all_draws_encoded = false;
            continue;
        };
        let need_switch = current_pipeline
            .as_ref()
            .is_none_or(|p| p != &target_pipeline);
        if need_switch {
            pass.set_pipeline(&target_pipeline);
            current_pipeline = Some(target_pipeline);
        }

        let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
            all_draws_encoded = false;
            continue;
        };
        pass.set_bind_group(2, model_bg, &[]);

        let Some(material_bind_group) = cmd.material_bind_group_for(MaterialPassMask::FORWARD)
        else {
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
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
        }
    }
    all_draws_encoded
}
