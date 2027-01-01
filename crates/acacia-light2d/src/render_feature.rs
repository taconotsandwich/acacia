//! `AcaciaLightRenderFeature2D` — fullscreen ambient + directional lighting pass.
//!
//! Reads `sprite_color`, applies all 2D lights from `LightBuffer2D`, and
//! blends the result over the configured target. Mirrors the deferred lighting pattern
//! at `crates/acacia-material/src/pbr_features.rs:130-294` but adapted for
//! the 2D sprite pipeline.

use acacia_core::Vector4;
use acacia_ecs::World;
use acacia_gpu::{GpuError, StreamedBuffer};
use acacia_render::RenderPassEvent;
use acacia_render::RenderTargetSettings;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_rhi::BufferUsages;

use crate::viewport::LightViewport2D;

mod resources;
use crate::cookies::LightCookies2D;
use crate::light_buffer::LightBuffer2D;
use crate::shadow_pass::SHADOW_MAP_2D_NAME;
use resources::build_draw_resources;

/// Fullscreen pass that composites ambient and directional 2D lighting onto
/// the sprite color buffer.
///
/// `requires` — `sprite_color` and `sprite_normal` from the sprite forward
/// pass, plus the 2D shadow map.
/// `produces` — the configured final composited output.
pub struct AcaciaLightRenderFeature2D {
    /// Graph resource that receives the lit 2D color. In a 2D-only runtime this
    /// is the frame target; inside the composite pipeline this is `"ldr"`.
    pub target: std::borrow::Cow<'static, str>,
    resources: std::sync::Arc<std::sync::Mutex<resources::LightPipelineCache>>,
    /// The camera viewport the pass reconstructs world positions from, and
    /// the background a clearing camera lights its sprites over.
    view: StreamedBuffer,
    upscale_uniform: acacia_render::FilterUniformSlot,
}

impl Default for AcaciaLightRenderFeature2D {
    fn default() -> Self {
        Self::with_target(acacia_render::FRAME_TARGET_GRAPH_OUTPUT)
    }
}

impl AcaciaLightRenderFeature2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
            resources: Default::default(),
            view: StreamedBuffer::new("light2d_view_uniform_buf", BufferUsages::UNIFORM),
            upscale_uniform: acacia_render::FilterUniformSlot::new("light2d_virtual_upscale"),
        }
    }
}

impl AcaciaRenderFeature for AcaciaLightRenderFeature2D {
    fn id(&self) -> &'static str {
        "acacia::light2d"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterPostProcessing)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "2D Lighting"
    }

    fn description(&self) -> &str {
        "Fullscreen ambient and directional 2D light pass over the sprite color buffer"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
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
            let encode_output = self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT && !format.is_srgb();
            let target_clear = background.map(|color| target_clear(color, encode_output));
            let shader_package = crate::shader_package::variant(world, "light2d", light2d_defines(encode_output));
            // The pass lights the part of the output the graph renders: all of an
            // intermediate target, which holds just that part, or that part of
            // the output itself. When the output uses a virtual render extent or
            // sub-texel overscan without a post composite, light into a virtual
            // target and upscale it with the output's filter and source UVs.
            let native = graph.native_output_rect();
            let virtual_upscale = self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT
                && ((graph.viewport_width(), graph.viewport_height()) != (native.2, native.3)
                    || graph.output_upscale().has_custom_source_uv());
            if virtual_upscale && let Some(clear) = target_clear {
                graph.set_clear_color(clear);
            }
            let pass_target: std::borrow::Cow<'static, str> = if virtual_upscale {
                "light2d_virtual".into()
            } else {
                self.target.clone()
            };
            let output_rect = (pass_target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT).then_some(native);
            let light_viewport = world.get_resource::<LightViewport2D>().map(|viewport| *viewport);
            let camera = light_viewport
                .zip(output_extent(graph, world))
                .map(|(viewport, (width, height))| viewport.uniform_over(width, height, native));
            let pixel_grid = light_viewport.map_or([0.0; 4], |viewport| viewport.pixel_grid);
            let view_stream = self.view.clone();

            let resources = std::sync::Arc::clone(&self.resources);
            graph.add_pass("light2d", move |b| {
                let sprite_color_id = b.read("sprite_color");
                let sprite_normal_id = b.read("sprite_normal");
                let shadow_map_id = b.read(SHADOW_MAP_2D_NAME);
                if virtual_upscale {
                    b.write_color_with_clear(
                        &pass_target,
                        format,
                        target_clear.unwrap_or(acacia_rhi::Color::TRANSPARENT),
                    );
                } else if let Some(clear) = target_clear {
                    b.write_color_with_clear(&pass_target, format, clear);
                } else {
                    b.write_color(&pass_target, format);
                }

                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(light_buffer) = world.get_resource::<LightBuffer2D>() else {
                        tracing::warn!("light2d: LightBuffer2D missing; skipping pass");
                        return;
                    };
                    let Some(cookies) = world.get_resource::<LightCookies2D>() else {
                        tracing::warn!("light2d: LightCookies2D missing; skipping pass");
                        return;
                    };
                    let cookie_binding = match cookies.binding(res.gpu) {
                        Ok(binding) => binding,
                        Err(error) => {
                            tracing::warn!(%error, "light2d: cookie binding creation failed; skipping pass");
                            return;
                        }
                    };

                    let Some(camera) = camera else {
                        tracing::warn!("light2d: LightViewport2D or the output missing; skipping pass");
                        return;
                    };

                    let Some(light_bg) = light_buffer.bind_group() else {
                        tracing::warn!("light2d: lights not streamed; skipping pass");
                        return;
                    };

                    let Some(sprite_color_handle) = res.allocations.texture_handle(sprite_color_id) else {
                        tracing::warn!("light2d: sprite_color texture handle missing");
                        return;
                    };
                    let Some(sprite_normal_handle) = res.allocations.texture_handle(sprite_normal_id) else {
                        tracing::warn!("light2d: sprite_normal texture handle missing");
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
                    // The camera viewport, the background a clearing camera
                    // lights its sprites over, and the art-pixel grid parameters.
                    let view = [
                        camera,
                        background.map_or([0.0; 4], |color| {
                            [color.r as f32, color.g as f32, color.b as f32, color.a as f32]
                        }),
                        pixel_grid,
                    ];
                    let Ok(view_buffer) = view_stream.write(res.gpu, bytemuck::bytes_of(&view), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes)
                    }) else {
                        tracing::warn!("light2d: view uniform buffer creation failed");
                        return;
                    };
                    let draw = match build_draw_resources(
                        res.gpu,
                        shader_package,
                        light_buffer.layout(),
                        sprite_color_view,
                        sprite_normal_view,
                        shadow_map_view,
                        cookie_binding,
                        &view_buffer,
                        background,
                        format,
                        &mut resources.lock().expect("light pipeline cache poisoned"),
                    ) {
                        Ok(draw) => draw,
                        Err(GpuError::PipelineNotReady) => return,
                        Err(error) => {
                            tracing::warn!(%error, "light2d: failed to build draw resources");
                            return;
                        }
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
            if virtual_upscale {
                let blend = background
                    .is_none()
                    .then_some(acacia_rhi::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                let filter_target = if graph.has_resource(&self.target) {
                    acacia_render::FilterTarget::Existing {
                        name: self.target.to_string(),
                        format,
                    }
                } else {
                    acacia_render::FilterTarget::Color {
                        name: self.target.to_string(),
                        format,
                    }
                };
                acacia_render::filters::add_upscale_pass_with_blend(
                    graph,
                    "light2d_upscale",
                    "light2d_virtual",
                    filter_target,
                    [native.0, native.1, native.2, native.3],
                    graph.output_upscale(),
                    self.upscale_uniform.clone(),
                    blend,
                );
            }
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaLightRenderFeature2D {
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
}

fn target_clear(color: acacia_rhi::Color, encode_output: bool) -> acacia_rhi::Color {
    if !encode_output {
        return color;
    }
    let encoded = acacia_core::Color::from_linear(Vector4::new(color.r as f32, color.g as f32, color.b as f32, 1.0));
    acacia_rhi::Color {
        r: encoded.r() as f64,
        g: encoded.g() as f64,
        b: encoded.b() as f64,
        a: color.a,
    }
}

/// The size of the graph's output, the target the camera renders to.
fn output_extent(graph: &RhiRenderGraph, world: &World) -> Option<(u32, u32)> {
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

#[cfg(test)]
#[path = "tests/render_feature/mod.rs"]
mod tests;
