use acacia_gpu::api::{BindGroup, RenderPass};
use acacia_render::RenderResources;

use crate::draw::AuthoredDrawCommand;
use crate::opaque_batches::TransparentCullBatch;
use crate::opaque_batches::draw::TransparentIndirectTarget;

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_authored_command(
    pass: &mut RenderPass<'_>,
    command: &AuthoredDrawCommand,
    resources: &RenderResources<'_>,
    camera: &BindGroup,
    light: &BindGroup,
    instances: Option<&BindGroup>,
    indirect: Option<(&TransparentIndirectTarget<'_>, TransparentCullBatch)>,
) -> bool {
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
    if indirect.is_none() {
        let Some(instances) = instances else {
            return false;
        };
        pass.set_bind_group(2, instances, &[]);
    }
    pass.set_bind_group(3, material, &[]);
    pass.set_vertex_buffer(0, vertex.slice(..));
    pass.set_index_buffer(index.slice(..), acacia_rhi::IndexFormat::Uint32);
    let mut encoded = !command.pipelines.is_empty();
    for handle in command.pipelines.iter() {
        let Ok(pipeline) = resources.pipelines.get_render(*handle) else {
            encoded = false;
            continue;
        };
        pass.set_pipeline(&pipeline);
        if let Some((target, batch)) = indirect {
            target.draw(pass, resources, batch);
        } else {
            pass.draw_indexed(0..command.gpu_mesh.index_count, 0, command.instance_range());
        }
    }
    encoded
}
