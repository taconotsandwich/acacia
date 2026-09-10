use acacia_render::RenderResources;

use crate::lit::LitPipelineRes;

pub(super) fn forward_plus_bind_group(
    resources: &RenderResources<'_>,
    pipeline: &LitPipelineRes,
    lights: &crate::LightBuffer3D,
) -> Option<acacia_gpu::api::BindGroup> {
    let light_buffer = resources.buffers.get(lights.buffer).ok()?;
    let params_id = *resources.resource_names.get("forward_plus_params")?;
    let clusters_id = *resources.resource_names.get("forward_plus_clusters")?;
    let indices_id = *resources.resource_names.get("forward_plus_light_indices")?;
    let params_handle = resources.allocations.buffer_handle(params_id)?;
    let clusters_handle = resources.allocations.buffer_handle(clusters_id)?;
    let indices_handle = resources.allocations.buffer_handle(indices_id)?;
    let params_buffer = resources.buffers.get(params_handle).ok()?;
    let clusters_buffer = resources.buffers.get(clusters_handle).ok()?;
    let indices_buffer = resources.buffers.get(indices_handle).ok()?;
    resources
        .gpu
        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("forward_plus_lighting"),
            layout: &pipeline.forward_plus_bg_layout,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: light_buffer.as_entire_binding(),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: params_buffer.as_entire_binding(),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: clusters_buffer.as_entire_binding(),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 3,
                    resource: indices_buffer.as_entire_binding(),
                },
            ],
        })
        .ok()
}
