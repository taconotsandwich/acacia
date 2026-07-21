//! Depth copy compute pass: extracts NDC depth from the GBuffer's emissive.a
//! into a standalone R32Float texture suitable for sampling in later passes.

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, ComputePipelineDescriptor, PipelineCompilationOptions,
    PipelineLayoutDescriptor, ShaderModuleDescriptor, TextureSampleType, TextureViewDimension,
};
use acacia_gpu::{ShaderStages, StorageTextureAccess, TextureFormat};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;

/// Extracts NDC depth from `emissive.a` into a sampable `R32Float` texture.
///
/// The GBuffer's emissive texture packs NDC depth in its alpha channel. This
/// compute pass copies that depth into a dedicated `depth_linear` texture so
/// downstream effects (HiZ, SSAO, SSR) can sample depth without binding the
/// full emissive target.
pub struct DepthCopyFeature;

impl RenderFeature for DepthCopyFeature {
    fn id(&self) -> &'static str {
        "acacia::depth_copy"
    }

    fn name(&self) -> &str {
        "Depth Copy"
    }

    fn description(&self) -> &str {
        "Extracts NDC depth from emissive.a into a sampable R32Float texture"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("emissive".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("depth_linear".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let shader_package = crate::shader_package::fixed(world, "depth_copy");

        graph.add_compute_pass("depth_copy", |b| {
            b.read("emissive");
            b.write_color("depth_linear", TextureFormat::R32Float);
            b.set_compute_execute(move |ctx, res| {
                let Some(&emissive_id) = res.resource_names.get("emissive") else {
                    tracing::warn!("depth_copy: emissive resource not found");
                    return;
                };
                let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                    tracing::warn!("depth_copy: depth_linear resource not found");
                    return;
                };
                let Some(emissive_handle) = res.allocations.texture_handle(emissive_id) else {
                    tracing::warn!("depth_copy: emissive texture handle missing");
                    return;
                };
                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                    tracing::warn!("depth_copy: depth_linear texture handle missing");
                    return;
                };
                let Ok(emissive_view) = res.textures.view(emissive_handle) else {
                    tracing::warn!("depth_copy: emissive texture view failed");
                    return;
                };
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
                                        sample_type: TextureSampleType::Float { filterable: false },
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
                            resource: BindingResource::TextureView(emissive_view),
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
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;
    use acacia_render::feature::PipelineSlot;

    #[test]
    fn depth_copy_requires_emissive() {
        let feature = DepthCopyFeature;
        let requires = feature.requires();
        assert_eq!(requires.len(), 1);
        assert!(requires.contains(&PipelineSlot::Color("emissive".into())));
    }

    #[test]
    fn depth_copy_produces_depth_linear() {
        let feature = DepthCopyFeature;
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Color("depth_linear".into())));
    }

    #[test]
    fn depth_copy_id_and_name() {
        let feature = DepthCopyFeature;
        assert_eq!(feature.id(), "acacia::depth_copy");
        assert_eq!(feature.name(), "Depth Copy");
        assert!(!feature.description().is_empty());
    }

    #[test]
    fn depth_copy_builds_compute_pass() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Provide the emissive input that depth_copy reads
        graph.add_pass("gbuffer", |b| {
            b.write_color("emissive", TextureFormat::Rgba16Float);
        });

        DepthCopyFeature.build(&mut graph, &world);

        assert_eq!(graph.pass_count(), 2);
    }

    #[test]
    fn depth_copy_appears_in_compiled_graph() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // gbuffer writes emissive
        graph.add_pass("gbuffer", |b| {
            b.write_color("emissive", TextureFormat::Rgba16Float);
        });

        // depth_copy reads emissive, writes depth_linear
        DepthCopyFeature.build(&mut graph, &world);

        // A consumer that reads depth_linear to keep it alive
        graph.add_pass("consumer", |b| {
            b.read("depth_linear");
            b.write_color("final_out", TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("final_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(names.contains(&"depth_copy"));
        assert!(names.contains(&"gbuffer"));
    }
}
