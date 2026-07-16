//! `Light2DRenderFeature` — fullscreen ambient + directional lighting pass.
//!
//! Reads `sprite_color`, applies all 2D lights from `Light2DBuffer`, and
//! writes the result to the configured present target. Mirrors the deferred lighting pattern
//! at `crates/acacia-material/src/pbr_features.rs:130-294` but adapted for
//! the 2D sprite pipeline.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use wgpu::util::DeviceExt;

use crate::components::Light2DViewport;
use crate::light_buffer::Light2DBuffer;
use crate::shadow_pass::SHADOW_MAP_2D_NAME;

/// Fullscreen pass that composites ambient and directional 2D lighting onto
/// the sprite color buffer.
///
/// `requires` — `sprite_color` (produced by the sprite forward pass).
/// `produces` — the configured final composited output.
///
/// Phase 3 will add `sprite_normal` to `requires` once the sprite MRT lands.
pub struct Light2DRenderFeature {
    /// Graph resource that receives the lit 2D color. In a 2D-only runtime this
    /// is the frame target; inside the composite pipeline this is `"ldr"`.
    pub target: std::borrow::Cow<'static, str>,
}

impl Default for Light2DRenderFeature {
    fn default() -> Self {
        Self {
            target: acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        }
    }
}

impl Light2DRenderFeature {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

impl RenderFeature for Light2DRenderFeature {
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
                        .copied()
                        .unwrap_or_default()
                        .ldr_format
                })
        } else {
            world
                .get_resource::<RenderTargetSettings>()
                .copied()
                .unwrap_or_default()
                .ldr_format
        };
        let target: &str = &self.target;

        graph.add_pass("light2d", |b| {
            b.read("sprite_color");
            b.read("sprite_normal");
            b.read(SHADOW_MAP_2D_NAME);
            b.write_color(target, format);

            b.set_execute_with_world(move |ctx, world, res| {
                let Some(light_buffer) = world.get_resource::<Light2DBuffer>() else {
                    tracing::warn!("light2d: Light2DBuffer missing; skipping pass");
                    return;
                };

                let Some(viewport) = world.get_resource::<Light2DViewport>().copied() else {
                    tracing::warn!("light2d: Light2DViewport missing; skipping pass");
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

                let device = res.gpu.device();

                let sprite_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("light2d_sprite_sampler"),
                    mag_filter: wgpu::FilterMode::Nearest,
                    min_filter: wgpu::FilterMode::Nearest,
                    ..Default::default()
                });

                // Group 0: 3 textures + 1 sampler. Sampler is shared between
                // color and normal (their UVs match — both are
                // viewport-relative sprite attachments). The shadow map is
                // sampled via textureLoad (no sampler needed) since it
                // requires integer coordinates anyway, and it is R32Float
                // (not filterable).
                let sprite_bgl =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("light2d_sprite_bgl"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: true,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: true,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 3,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: false,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: None,
                            },
                        ],
                    });

                let sprite_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("light2d_sprite_bg"),
                    layout: &sprite_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(sprite_color_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&sprite_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(sprite_normal_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(shadow_map_view),
                        },
                    ],
                });

                // Bind group layout for the light storage buffer (group 1, binding 0).
                // Constructed per-frame from the stored layout handle so we can share
                // the layout with the bind group created at init time.
                let Ok(light_bgl) = res.bind_groups.get_layout(light_buffer.bind_group_layout)
                else {
                    tracing::warn!("light2d: light bind group layout lookup failed");
                    return;
                };

                // Group 2: LightViewUniform — cam_uniform vec4 for world-position
                // reconstruction in the point-light branch of the fragment shader.
                let view_uniform_bgl =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("light2d_view_uniform_bgl"),
                        entries: &[wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        }],
                    });

                // Upload cam_uniform as a 16-byte uniform buffer ([f32; 4]).
                let cam_uniform_bytes = bytemuck::bytes_of(&viewport.cam_uniform);
                let view_uniform_buffer =
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("light2d_view_uniform_buf"),
                        contents: cam_uniform_bytes,
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                let view_uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("light2d_view_uniform_bg"),
                    layout: &view_uniform_bgl,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: view_uniform_buffer.as_entire_binding(),
                    }],
                });

                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("light2d_pipeline_layout"),
                        bind_group_layouts: &[&sprite_bgl, light_bgl, &view_uniform_bgl],
                        immediate_size: 0,
                    });

                let shader_src =
                    include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/light2d.wgsl"));
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("light2d_shader"),
                    source: wgpu::ShaderSource::Wgsl(shader_src.into()),
                });

                let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("light2d_pipeline"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader_module,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader_module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    multiview_mask: None,
                    cache: None,
                });

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &sprite_bg, &[]);
                pass.set_bind_group(1, light_bg, &[]);
                pass.set_bind_group(2, &view_uniform_bg, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::feature::RenderFeature;
    use acacia_render::graph::RenderGraph;

    #[test]
    fn feature_id_is_stable() {
        let feature = Light2DRenderFeature::default();
        assert_eq!(feature.id(), "acacia::light2d");
    }

    #[test]
    fn feature_requires_sprite_color_and_normal() {
        let feature = Light2DRenderFeature::default();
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
        let feature = Light2DRenderFeature::with_target("ldr");
        let produces = feature.produces();
        assert_eq!(produces, vec![PipelineSlot::Color("ldr".into())]);
    }

    #[test]
    fn build_adds_light2d_pass_to_graph() {
        use acacia_ecs::world::World;

        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // The sprite pass must exist before the feature's read("sprite_color") +
        // read("sprite_normal") calls. Phase 3 added sprite_normal as a
        // required upstream attachment; Phase 5 added shadow_map_2d.
        graph.add_pass("sprite_forward", |b| {
            b.write_color("sprite_color", wgpu::TextureFormat::Rgba8UnormSrgb);
            b.write_color("sprite_normal", wgpu::TextureFormat::Rgba16Float);
        });
        graph.add_compute_pass("shadow2d", |b| {
            b.write_color_fixed(SHADOW_MAP_2D_NAME, wgpu::TextureFormat::R32Float, 256, 16);
        });

        let feature = Light2DRenderFeature::default();
        feature.build(&mut graph, &world);

        assert_eq!(graph.pass_count(), 3);
    }
}
