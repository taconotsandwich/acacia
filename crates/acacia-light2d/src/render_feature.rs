//! `LightRenderFeature2D` — fullscreen ambient + directional lighting pass.
//!
//! Reads `sprite_color`, applies all 2D lights from `LightBuffer2D`, and
//! writes the result to the configured present target. Mirrors the deferred lighting pattern
//! at `crates/acacia-material/src/pbr_features.rs:130-294` but adapted for
//! the 2D sprite pipeline.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;

use crate::components::LightViewport2D;
use crate::light_buffer::LightBuffer2D;
use crate::shadow_pass::SHADOW_MAP_2D_NAME;

/// Fullscreen pass that composites ambient and directional 2D lighting onto
/// the sprite color buffer.
///
/// `requires` — `sprite_color` and `sprite_normal` from the sprite forward
/// pass, plus the 2D shadow map.
/// `produces` — the configured final composited output.
pub struct LightRenderFeature2D {
    /// Graph resource that receives the lit 2D color. In a 2D-only runtime this
    /// is the frame target; inside the composite pipeline this is `"ldr"`.
    pub target: std::borrow::Cow<'static, str>,
}

impl Default for LightRenderFeature2D {
    fn default() -> Self {
        Self {
            target: acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        }
    }
}

impl LightRenderFeature2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

impl RenderFeature for LightRenderFeature2D {
    fn id(&self) -> &'static str {
        "acacia::light2d"
    }

    fn name(&self) -> &str {
        "2D Lighting"
    }

    fn description(&self) -> &str {
        "Fullscreen ambient and directional 2D light pass over the sprite color buffer"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("sprite_color".into()),
            PipelineSlot::Color("sprite_normal".into()),
            PipelineSlot::Color(SHADOW_MAP_2D_NAME.into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.to_string())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let format = if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            world
                .get_resource::<acacia_render::FrameTarget>()
                .map(|target| target.format)
                .unwrap_or_else(|| {
                    world
                        .get_resource::<RenderTargetSettings>()
                        .map(|settings| *settings)
                        .unwrap_or_default()
                        .ldr_format
                })
        } else {
            world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .ldr_format
        };
        let target: &str = &self.target;
        let shader_package = crate::shader_package::fixed(world, "light2d");

        graph.add_pass("light2d", move |b| {
            b.read("sprite_color");
            b.read("sprite_normal");
            b.read(SHADOW_MAP_2D_NAME);
            b.write_color(target, format);

            b.set_execute_with_world(move |ctx, world, res| {
                let Some(light_buffer) = world.get_resource::<LightBuffer2D>() else {
                    tracing::warn!("light2d: LightBuffer2D missing; skipping pass");
                    return;
                };

                let Some(viewport) = world
                    .get_resource::<LightViewport2D>()
                    .map(|viewport| *viewport)
                else {
                    tracing::warn!("light2d: LightViewport2D missing; skipping pass");
                    return;
                };

                let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                    tracing::warn!("light2d: light bind group lookup failed");
                    return;
                };

                // Resolve both color and normal source textures from the graph.
                let Some(&sprite_color_id) = res.resource_names.get("sprite_color") else {
                    tracing::warn!("light2d: sprite_color resource not found in graph");
                    return;
                };
                let Some(&sprite_normal_id) = res.resource_names.get("sprite_normal") else {
                    tracing::warn!("light2d: sprite_normal resource not found in graph");
                    return;
                };
                let Some(sprite_color_handle) = res.allocations.texture_handle(sprite_color_id)
                else {
                    tracing::warn!("light2d: sprite_color texture handle missing");
                    return;
                };
                let Some(sprite_normal_handle) = res.allocations.texture_handle(sprite_normal_id)
                else {
                    tracing::warn!("light2d: sprite_normal texture handle missing");
                    return;
                };
                let Some(&shadow_map_id) = res.resource_names.get(SHADOW_MAP_2D_NAME) else {
                    tracing::warn!("light2d: shadow_map_2d resource not found in graph");
                    return;
                };
                let Some(shadow_map_handle) = res.allocations.texture_handle(shadow_map_id) else {
                    tracing::warn!("light2d: shadow_map_2d texture handle missing");
                    return;
                };

                let Ok(sprite_color_view) = res.textures.view(sprite_color_handle) else {
                    tracing::warn!("light2d: sprite_color texture view failed");
                    return;
                };
                let Ok(sprite_normal_view) = res.textures.view(sprite_normal_handle) else {
                    tracing::warn!("light2d: sprite_normal texture view failed");
                    return;
                };
                let Ok(shadow_map_view) = res.textures.view(shadow_map_handle) else {
                    tracing::warn!("light2d: shadow_map_2d texture view failed");
                    return;
                };

                let Ok(light_bgl) = res.bind_groups.get_layout(light_buffer.bind_group_layout)
                else {
                    tracing::warn!("light2d: light bind group layout lookup failed");
                    return;
                };

                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("light2d: baked shader package is not linked");
                    return;
                };
                let Ok(draw) = build_draw_resources(
                    res.gpu,
                    shader_package,
                    light_bgl,
                    sprite_color_view,
                    sprite_normal_view,
                    shadow_map_view,
                    viewport.cam_uniform,
                    format,
                ) else {
                    tracing::warn!("light2d: failed to build draw resources");
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(&draw.pipeline);
                pass.set_bind_group(0, &draw.sprite_bind_group, &[]);
                pass.set_bind_group(1, light_bg, &[]);
                pass.set_bind_group(2, &draw.view_bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

struct LightDrawResources2D {
    sprite_bind_group: acacia_gpu::api::BindGroup,
    view_bind_group: acacia_gpu::api::BindGroup,
    pipeline: acacia_gpu::api::RenderPipeline,
}

#[allow(clippy::too_many_arguments)]
fn build_draw_resources(
    gpu: &acacia_gpu::GpuDevice,
    shader_package: &acacia_gpu::ShaderArtifactPackage,
    light_layout: &acacia_gpu::api::BindGroupLayout,
    color_view: &acacia_gpu::api::TextureView,
    normal_view: &acacia_gpu::api::TextureView,
    shadow_view: &acacia_gpu::api::TextureView,
    camera: [f32; 4],
    format: acacia_gpu::api::TextureFormat,
) -> Result<LightDrawResources2D, acacia_gpu::GpuError> {
    let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
        label: Some("light2d_sprite_sampler"),
        mag_filter: acacia_gpu::api::FilterMode::Nearest,
        min_filter: acacia_gpu::api::FilterMode::Nearest,
        ..Default::default()
    })?;
    let sprite_layout =
        gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
            label: Some("light2d_sprite_bgl"),
            entries: &[
                texture_layout_entry(0, true),
                acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                    ty: acacia_gpu::api::BindingType::Sampler(
                        acacia_gpu::api::SamplerBindingType::Filtering,
                    ),
                    count: None,
                },
                texture_layout_entry(2, true),
                texture_layout_entry(3, false),
            ],
        })?;
    let sprite_bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("light2d_sprite_bg"),
        layout: &sprite_layout,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::TextureView(color_view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: acacia_gpu::api::BindingResource::Sampler(&sampler),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 2,
                resource: acacia_gpu::api::BindingResource::TextureView(normal_view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 3,
                resource: acacia_gpu::api::BindingResource::TextureView(shadow_view),
            },
        ],
    })?;
    let view_layout =
        gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
            label: Some("light2d_view_uniform_bgl"),
            entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })?;
    let view_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
        label: Some("light2d_view_uniform_buf"),
        contents: bytemuck::bytes_of(&camera),
        usage: acacia_gpu::api::BufferUsages::UNIFORM,
    })?;
    let view_bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("light2d_view_uniform_bg"),
        layout: &view_layout,
        entries: &[acacia_gpu::api::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    })?;
    let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("light2d_pipeline_layout"),
        bind_group_layouts: &[Some(&sprite_layout), Some(light_layout), Some(&view_layout)],
        immediate_size: 0,
    })?;
    let shader = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some("light2d_shader"),
        package: shader_package,
    })?;
    let pipeline = gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some("light2d_pipeline"),
        layout: Some(&layout),
        vertex: acacia_gpu::api::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: acacia_gpu::api::PrimitiveState {
            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: acacia_gpu::api::MultisampleState::default(),
        fragment: Some(acacia_gpu::api::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(acacia_gpu::api::ColorTargetState {
                format,
                blend: None,
                write_mask: acacia_gpu::api::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })?;
    Ok(LightDrawResources2D {
        sprite_bind_group,
        view_bind_group,
        pipeline,
    })
}

fn texture_layout_entry(binding: u32, filterable: bool) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
        ty: acacia_gpu::api::BindingType::Texture {
            sample_type: acacia_gpu::api::TextureSampleType::Float { filterable },
            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::feature::RenderFeature;
    use acacia_render::graph::RenderGraph;

    #[test]
    fn feature_id_is_stable() {
        let feature = LightRenderFeature2D::default();
        assert_eq!(feature.id(), "acacia::light2d");
    }

    #[test]
    fn feature_requires_sprite_color_and_normal() {
        let feature = LightRenderFeature2D::default();
        let requires = feature.requires();
        assert_eq!(
            requires,
            vec![
                PipelineSlot::Color("sprite_color".into()),
                PipelineSlot::Color("sprite_normal".into()),
                PipelineSlot::Color(SHADOW_MAP_2D_NAME.into()),
            ]
        );
    }

    #[test]
    fn feature_produces_configured_target() {
        let feature = LightRenderFeature2D::with_target("ldr");
        let produces = feature.produces();
        assert_eq!(produces, vec![PipelineSlot::Color("ldr".into())]);
    }

    #[test]
    fn build_adds_light2d_pass_to_graph() {
        use acacia_ecs::world::World;

        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // The sprite and shadow passes must exist before the feature reads
        // sprite_color, sprite_normal, and shadow_map_2d.
        graph.add_pass("sprite_forward", |b| {
            b.write_color(
                "sprite_color",
                acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
            );
            b.write_color("sprite_normal", acacia_gpu::api::TextureFormat::Rgba16Float);
        });
        graph.add_compute_pass("shadow2d", |b| {
            b.write_color_fixed(
                SHADOW_MAP_2D_NAME,
                acacia_gpu::api::TextureFormat::R32Float,
                256,
                16,
            );
        });

        let feature = LightRenderFeature2D::default();
        feature.build(&mut graph, &world);

        assert_eq!(graph.pass_count(), 3);
    }
}
