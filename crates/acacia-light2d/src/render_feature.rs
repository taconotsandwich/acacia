//! `LightRenderFeature2D` — fullscreen ambient + directional lighting pass.
//!
//! Reads `sprite_color`, applies all 2D lights from `LightBuffer2D`, and
//! blends the result over the configured target. Mirrors the deferred lighting pattern
//! at `crates/acacia-material/src/pbr_features.rs:130-294` but adapted for
//! the 2D sprite pipeline.

use acacia_ecs::World;
use acacia_gpu::api::BufferUsages;
use acacia_gpu::StreamedBuffer;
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
    /// The camera viewport the pass reconstructs world positions from.
    view: StreamedBuffer,
}

impl Default for LightRenderFeature2D {
    fn default() -> Self {
        Self::with_target(acacia_render::FRAME_TARGET_GRAPH_OUTPUT)
    }
}

impl LightRenderFeature2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
            view: StreamedBuffer::new("light2d_view_uniform_buf", BufferUsages::UNIFORM),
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
        if !graph.has_resource("sprite_color") || !graph.has_resource("sprite_normal") {
            return;
        }
        let format = if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            acacia_render::graph_output_format(graph, world).unwrap_or_else(|| {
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
        // Sprite preparation leaves a clearing camera's background in
        // linear light. The actual lighting target determines its store
        // encoding, including when it differs from the frame output.
        let background = if world
            .get_resource::<acacia_render::CurrentRenderCamera>()
            .is_some_and(|camera| camera.kind == Some(acacia_render::CameraSourceKind::Camera3D))
        {
            None
        } else {
            graph.color_clear()
        };
        let encode_output =
            self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT && !format.is_srgb();
        let target_clear = background.map(|color| target_clear(color, encode_output));
        let target: &str = &self.target;
        let shader_package =
            crate::shader_package::variant(world, "light2d", light2d_defines(encode_output));
        // The pass lights the part of the output the graph renders: all of an
        // intermediate target, which holds just that part, or that part of
        // the output itself.
        let native = graph.native_output_rect();
        let output_rect =
            (self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT).then_some(native);
        let camera = world
            .get_resource::<LightViewport2D>()
            .zip(output_extent(graph, world))
            .map(|(viewport, (width, height))| viewport.uniform_over(width, height, native));

        graph.add_pass("light2d", move |b| {
            b.read("sprite_color");
            b.read("sprite_normal");
            b.read(SHADOW_MAP_2D_NAME);
            if let Some(clear) = target_clear {
                b.write_color_with_clear(target, format, clear);
            } else {
                b.write_color(target, format);
            }

            b.set_execute_with_world(move |ctx, world, res| {
                let Some(light_buffer) = world.get_resource::<LightBuffer2D>() else {
                    tracing::warn!("light2d: LightBuffer2D missing; skipping pass");
                    return;
                };

                let Some(camera) = camera else {
                    tracing::warn!("light2d: LightViewport2D or the output missing; skipping pass");
                    return;
                };

                let Some(light_bg) = light_buffer.bind_group() else {
                    tracing::warn!("light2d: lights not streamed; skipping pass");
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

                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("light2d: baked shader package is not linked");
                    return;
                };
                let Ok(view_buffer) = view_stream.write(
                    res.gpu,
                    bytemuck::bytes_of(&viewport.cam_uniform),
                    |buffer, bytes| ctx.write_buffer(buffer, 0, bytes),
                ) else {
                    tracing::warn!("light2d: view uniform buffer creation failed");
                    return;
                };
                let Ok(draw) = build_draw_resources(
                    res.gpu,
                    shader_package,
                    light_buffer.layout(),
                    sprite_color_view,
                    sprite_normal_view,
                    shadow_map_view,
                    camera,
                    background,
                    format,
                ) else {
                    tracing::warn!("light2d: failed to build draw resources");
                    return;
                };

                let pass = ctx.pass();
                if let Some((x, y, width, height)) = output_rect {
                    pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
                    pass.set_scissor_rect(x, y, width, height);
                }
                pass.set_pipeline(&draw.pipeline);
                pass.set_bind_group(0, &draw.sprite_bind_group, &[]);
                pass.set_bind_group(1, light_bg, &[]);
                pass.set_bind_group(2, &draw.view_bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

fn target_clear(color: acacia_gpu::api::Color, encode_output: bool) -> acacia_gpu::api::Color {
    if !encode_output {
        return color;
    }
    let encode = |channel: f64| {
        if channel <= 0.0031308 {
            channel * 12.92
        } else {
            1.055 * channel.powf(1.0 / 2.4) - 0.055
        }
    };
    acacia_gpu::api::Color {
        r: encode(color.r),
        g: encode(color.g),
        b: encode(color.b),
        a: color.a,
    }
}

/// The size of the graph's output, the target the camera renders to.
fn output_extent(graph: &RenderGraph, world: &World) -> Option<(u32, u32)> {
    let texture = graph.imported_texture(acacia_render::FRAME_TARGET_GRAPH_OUTPUT)?;
    let textures = world.get_resource::<acacia_gpu::TextureStore>()?;
    let texture = textures.texture(texture).ok()?;
    Some((texture.width(), texture.height()))
}

/// The defines the lighting pass compiles with for a `format` target: the lit
/// sprites are linear light, which a format that does not encode to sRGB on
/// store takes encoded.
fn light2d_defines(encode_output: bool) -> std::collections::BTreeSet<String> {
    let mut defines = std::collections::BTreeSet::new();
    if encode_output {
        defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_string());
    }
    defines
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
    background: Option<acacia_gpu::api::Color>,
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
        contents: bytemuck::bytes_of(&[
            camera,
            background.map_or([0.0; 4], |color| {
                [
                    color.r as f32,
                    color.g as f32,
                    color.b as f32,
                    color.a as f32,
                ]
            }),
        ]),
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
                // A clearing camera replaces its view with the lit sprites
                // over its unlit background. A loading camera composites
                // only its sprites over the previous output.
                blend: background
                    .is_none()
                    .then_some(acacia_gpu::api::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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
#[path = "tests/render_feature/mod.rs"]
mod tests;
