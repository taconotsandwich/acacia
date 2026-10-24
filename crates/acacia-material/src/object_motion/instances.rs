use acacia_ecs::World;
use acacia_gpu::api;
use acacia_render::{PassBuilder, RenderPassContext, RenderResources};

use super::ObjectMotionGpu;
use crate::draw::{DrawLists, GpuDrivenDraw};
use crate::gpu_driven_lit::LitGpuDrivenDraw;

pub(super) fn reads(builder: &mut PassBuilder<'_>, world: &World) -> bool {
    let enabled = world
        .get_resource::<GpuDrivenDraw>()
        .is_some_and(|draw| draw.enabled)
        || world
            .get_resource::<LitGpuDrivenDraw>()
            .is_some_and(|draw| draw.enabled);
    let names = ["instance_data", "visible_instances", "indirect_args"];
    if !enabled || !names.iter().all(|name| builder.has_resource(name)) {
        return false;
    }
    for name in names {
        builder.read_buffer(name);
    }
    true
}

pub(super) fn draw(
    context: &mut RenderPassContext<'_>,
    world: &World,
    resources: &RenderResources<'_>,
    motion: &ObjectMotionGpu,
    pipeline: &api::RenderPipeline,
    camera: &api::BindGroup,
) {
    let resolve = |name: &str| {
        resources
            .resource_names
            .get(name)
            .and_then(|id| resources.allocations.buffer_handle(*id))
            .and_then(|handle| resources.buffers.get(handle).ok())
    };
    let (Some(instances), Some(visible), Some(arguments)) = (
        resolve("instance_data"),
        resolve("visible_instances"),
        resolve("indirect_args"),
    ) else {
        return;
    };
    let batches = world
        .get_resource::<GpuDrivenDraw>()
        .filter(|draw| draw.enabled)
        .and_then(|draw| draw.batches.clone())
        .or_else(|| {
            world
                .get_resource::<LitGpuDrivenDraw>()
                .filter(|draw| draw.enabled)
                .and_then(|draw| draw.batches.clone())
        });
    let lists = world.get_resource::<DrawLists>();
    let geometry = batches
        .as_ref()
        .map(|batch| (batch.vertex_buffer, batch.index_buffer, batch.batch_count))
        .or_else(|| {
            lists
                .as_deref()?
                .unlit
                .iter()
                .find(|draw| draw.instances.is_none())
                .map(|draw| (draw.vertex_buffer(), draw.gpu_mesh.index_buffer, 1))
        });
    let Some((vertices, indices, count)) = geometry else {
        return;
    };
    let (Ok(vertices), Ok(indices)) = (
        resources.buffers.get(vertices),
        resources.buffers.get(indices),
    ) else {
        return;
    };
    let Ok(group) = resources.gpu.create_bind_group(&api::BindGroupDescriptor {
        label: Some("object_motion_instances"),
        layout: &motion.instance_layout,
        entries: &[
            api::BindGroupEntry {
                binding: 1,
                resource: instances.as_entire_binding(),
            },
            api::BindGroupEntry {
                binding: 2,
                resource: visible.as_entire_binding(),
            },
        ],
    }) else {
        return;
    };
    let pass = context.pass();
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, camera, &[]);
    pass.set_bind_group(1, &group, &[]);
    pass.set_vertex_buffer(0, vertices.slice(..));
    pass.set_index_buffer(indices.slice(..), api::IndexFormat::Uint32);
    let mut dispatcher = acacia_render3d::RenderPassDispatcher::new(pass, arguments);
    acacia_render3d::dispatch_indirect_draws(
        &mut dispatcher,
        resources.gpu.supports_multi_draw_indirect(),
        0,
        count,
    );
}
