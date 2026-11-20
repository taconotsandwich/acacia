use acacia_gpu::api::{BindGroup, Buffer, RenderPass};
use acacia_render::RenderResources;
use acacia_render3d::{RenderPassDispatcher, dispatch_indirect_draws};

use crate::draw::AuthoredDrawCommand;

pub(super) fn draw_authored_command(
    pass: &mut RenderPass<'_>,
    command: &AuthoredDrawCommand,
    resources: &RenderResources<'_>,
    camera: &BindGroup,
    light: &BindGroup,
    indirect: Option<&Buffer>,
) -> bool {
    let Ok(model) = resources.bind_groups.get_group(command.model_bind_group) else {
        return false;
    };
    let Ok(material) = resources.bind_groups.get_group(command.material_bind_group) else {
        return false;
    };
    let Ok(vertex) = resources.buffers.get(command.vertex_buffer()) else {
        return false;
    };
    let Ok(index) = resources.buffers.get(command.gpu_mesh.index_buffer) else {
        return false;
    };

    pass.set_bind_group(0, camera, &[]);
    pass.set_bind_group(1, light, &[]);
    pass.set_bind_group(2, model, &[]);
    pass.set_bind_group(3, material, &[]);
    pass.set_vertex_buffer(0, vertex.slice(..));
    pass.set_index_buffer(index.slice(..), acacia_gpu::IndexFormat::Uint32);
    let mut encoded = !command.pipelines.is_empty();
    for handle in command.pipelines.iter() {
        let Ok(pipeline) = resources.pipelines.get_render(*handle) else {
            encoded = false;
            continue;
        };
        pass.set_pipeline(&pipeline);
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
    encoded
}
