use acacia_gpu::api::{BindGroup, Buffer, RenderPass};
use acacia_render::RenderResources;
use acacia_render3d::{dispatch_indirect_draws, RenderPassDispatcher};

use crate::draw::AuthoredDrawCommand;

pub(super) fn draw_authored_command(
    pass: &mut RenderPass<'_>,
    command: &AuthoredDrawCommand,
    resources: &RenderResources<'_>,
    camera: &BindGroup,
    light: &BindGroup,
    instance: &BindGroup,
    indirect: Option<&Buffer>,
) {
    let Ok(model) = resources.bind_groups.get_group(command.model_bind_group) else {
        return;
    };
    let Ok(material) = resources.bind_groups.get_group(command.material_bind_group) else {
        return;
    };
    let Ok(vertex) = resources.buffers.get(command.vertex_buffer()) else {
        return;
    };
    let Ok(index) = resources.buffers.get(command.gpu_mesh.index_buffer) else {
        return;
    };

    pass.set_bind_group(0, camera, &[]);
    pass.set_bind_group(1, light, &[]);
    pass.set_bind_group(2, model, &[]);
    pass.set_bind_group(3, material, &[]);
    pass.set_bind_group(4, instance, &[]);
    pass.set_vertex_buffer(0, vertex.slice(..));
    pass.set_index_buffer(index.slice(..), acacia_gpu::IndexFormat::Uint32);
    for pipeline in command
        .pipelines
        .iter()
        .filter_map(|pipeline| resources.pipelines.get_render(*pipeline).ok())
    {
        pass.set_pipeline(pipeline);
        if let (Some(indirect), Some(offset)) = (indirect, command.indirect_args_offset) {
            let mut dispatcher = RenderPassDispatcher::new(pass, indirect);
            dispatch_indirect_draws(
                &mut dispatcher,
                resources.gpu.supports_multi_draw_indirect(),
                offset,
                1,
            );
        } else {
            pass.draw_indexed(0..command.gpu_mesh.index_count, 0, 0..1);
        }
    }
}
