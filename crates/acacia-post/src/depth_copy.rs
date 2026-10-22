//! Copy the scene depth into a full-precision R32Float texture for sampling.

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, ComputePipelineDescriptor, PipelineCompilationOptions,
    PipelineLayoutDescriptor, ShaderModuleDescriptor, TextureSampleType, TextureViewDimension,
};
use acacia_gpu::{ShaderStages, StorageTextureAccess, TextureFormat};
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::graph::RenderGraph;

/// Copies NDC depth from the scene depth attachment into `depth_linear`.
/// The graph resolves multisampled depth before the pass samples it.
pub struct DepthCopyFeature;

impl RenderFeature for DepthCopyFeature {
    fn id(&self) -> &'static str {
        "acacia::depth_copy"
    }

    // The deferred pipeline exposes its G-buffer depth through this pass.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Depth Copy"
    }

    fn description(&self) -> &str {
        "Copies scene depth into a full-precision R32Float texture"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("depth_linear".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if graph.has_resource("depth_linear") {
            return;
        }
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let shader_package = crate::shader_package::fixed(world, "depth_copy");

        graph.add_compute_pass("depth_copy", |b| {
            b.read("depth");
            b.write_color("depth_linear", TextureFormat::R32Float);
            b.set_compute_execute(move |ctx, res| {
                let Some(&source_id) = res.resource_names.get("depth") else {
                    tracing::warn!("depth_copy: source depth resource not found");
                    return;
                };
                let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                    tracing::warn!("depth_copy: depth_linear resource not found");
                    return;
                };
                let Some(source_handle) = res.allocations.texture_handle(source_id) else {
                    tracing::warn!("depth_copy: source depth texture handle missing");
                    return;
                };
                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                    tracing::warn!("depth_copy: depth_linear texture handle missing");
                    return;
                };
                let Ok(source_texture) = res.textures.texture(source_handle) else {
                    tracing::warn!("depth_copy: source depth texture missing");
                    return;
                };
                let source_view =
                    source_texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                        aspect: acacia_gpu::api::TextureAspect::DepthOnly,
                        ..Default::default()
                    });
                let Ok(depth_view) = res.textures.view(depth_handle) else {
                    tracing::warn!("depth_copy: depth_linear texture view failed");
                    return;
                };

                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("depth_copy: baked shader package missing");
                    return;
                };
                let Ok(bind_group_layout) =
                    res.gpu
                        .create_bind_group_layout(&BindGroupLayoutDescriptor {
                            label: Some("depth_copy_bgl"),
                            entries: &[
                                BindGroupLayoutEntry {
                                    binding: 0,
                                    visibility: ShaderStages::COMPUTE,
                                    ty: BindingType::Texture {
                                        sample_type: TextureSampleType::Depth,
                                        view_dimension: TextureViewDimension::D2,
                                        multisampled: false,
                                    },
                                    count: None,
                                },
                                BindGroupLayoutEntry {
                                    binding: 1,
                                    visibility: ShaderStages::COMPUTE,
                                    ty: BindingType::StorageTexture {
                                        access: StorageTextureAccess::WriteOnly,
                                        format: TextureFormat::R32Float,
                                        view_dimension: TextureViewDimension::D2,
                                    },
                                    count: None,
                                },
                            ],
                        })
                else {
                    return;
                };

                let Ok(bind_group) = res.gpu.create_bind_group(&BindGroupDescriptor {
                    label: Some("depth_copy_bg"),
                    layout: &bind_group_layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(&source_view),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::TextureView(depth_view),
                        },
                    ],
                }) else {
                    return;
                };

                let Ok(pipeline_layout) =
                    res.gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some("depth_copy_layout"),
                        bind_group_layouts: &[Some(&bind_group_layout)],
                        immediate_size: 0,
                    })
                else {
                    return;
                };

                let Ok(shader_module) = res.gpu.create_shader_module(&ShaderModuleDescriptor {
                    label: Some("depth_copy_shader"),
                    package: shader_package,
                }) else {
                    return;
                };

                let Ok(pipeline) = res.gpu.create_compute_pipeline(&ComputePipelineDescriptor {
                    label: Some("depth_copy_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    cache: None,
                }) else {
                    return;
                };

                let wg_x = vp_width.div_ceil(8);
                let wg_y = vp_height.div_ceil(8);

                let pass = ctx.pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "depth_copy: dispatched {}x{} workgroups ({}x{} pixels)",
                    wg_x,
                    wg_y,
                    vp_width,
                    vp_height,
                );
            });
        });
    }
}

#[cfg(test)]
#[path = "tests/depth_copy/mod.rs"]
mod tests;
