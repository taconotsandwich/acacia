use std::sync::Arc;

use acacia_gpu::StreamedBuffer;
use acacia_gpu::api::{BindGroupDescriptor, BindGroupEntry, BindingResource};
use acacia_render::ResourceSizing;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::engine::RhiRenderGraph;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};

use super::pipelines::VolumetricIntegratePipeline;
use super::resources::{VolumetricShaderPackages, froxel_params};
use super::uniforms::IntegrateParamsGpu;

/// Integrates the froxel grid along each froxel column into
/// `"volumetric_volume"`, a grid-sized Rgba16Float volume whose texel z holds
/// the fog from the eye to the far edge of slice z.
pub(super) fn add_volumetric_integrate_pass(
    graph: &mut RhiRenderGraph,
    grid_size: [u32; 3],
    viewport_size: [u32; 2],
    pipeline: Arc<PostPipelineCell<VolumetricIntegratePipeline>>,
    shaders: Arc<VolumetricShaderPackages>,
    params_stream: StreamedBuffer,
) {
    graph.add_compute_pass("volumetric_integrate", |builder| {
        let froxel_id = builder.read_buffer("froxel_grid");
        let volume_id = builder.write_volume(
            "volumetric_volume",
            acacia_rhi::TextureFormat::Rgba16Float,
            ResourceSizing::Fixed {
                width: grid_size[0],
                height: grid_size[1],
            },
            grid_size[2],
        );
        builder.set_compute_execute_with_world(move |context, world, resources| {
            let Some(froxel_handle) = resources.allocations.buffer_handle(froxel_id) else {
                tracing::warn!("volumetric_integrate: froxel_grid handle missing");
                return;
            };
            let Some(volume_handle) = resources.allocations.texture_handle(volume_id) else {
                tracing::warn!("volumetric_integrate: volumetric_volume handle missing");
                return;
            };
            let Ok(froxel_buffer) = resources.buffers.get(froxel_handle) else {
                tracing::warn!("volumetric_integrate: froxel buffer lookup failed");
                return;
            };
            let Ok(volume_view) = resources.textures.view(volume_handle) else {
                tracing::warn!("volumetric_integrate: volumetric_volume view failed");
                return;
            };

            let gpu = resources.gpu;
            let params = IntegrateParamsGpu {
                froxel: froxel_params(world, grid_size, viewport_size),
                pre_exposure: world
                    .get_resource::<CurrentRenderCameraOutput>()
                    .map_or(1.0, |output| output.pre_exposure),
            };
            let Ok(params_buffer) = params_stream.write(gpu, &params.encode(), |buffer, bytes| {
                context.write_buffer(buffer, 0, bytes);
            }) else {
                return;
            };
            let Some(package) = shaders.integrate.as_ref() else {
                return;
            };
            let Ok(pipeline) = pipeline
                .get_or_try_build(PostPipelineKey::variant_only(gpu.supports_f16(), gpu.id()), || {
                    VolumetricIntegratePipeline::build(gpu, package)
                })
            else {
                return;
            };
            let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("volumetric_integrate_bg"),
                layout: &pipeline.layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: params_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: froxel_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(volume_view),
                    },
                ],
            }) else {
                return;
            };

            let workgroups = [grid_size[0].div_ceil(8), grid_size[1].div_ceil(8)];
            let pass = context.pass();
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(workgroups[0], workgroups[1], 1);
            tracing::trace!(
                "volumetric_integrate: dispatched {}x{} workgroups ({}x{} froxel columns)",
                workgroups[0],
                workgroups[1],
                grid_size[0],
                grid_size[1],
            );
        });
    });
}
