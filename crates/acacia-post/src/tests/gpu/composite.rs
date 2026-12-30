//! The composite blit drawn on a device. The output stage of
//! `acacia-render` shows a frame at the `Graphics` brightness, so the
//! composite never does.

use acacia_ecs::World;
use acacia_render::engine::{RhiRenderGraph, run_feature_passes};
use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, Graphics};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};
use acacia_shader::ShaderVariantCache;

use super::{GpuGraphContext, block_on, post_shader_library, upload_texture_2d};
use crate::composite::AcaciaCompositeFeature;
use crate::fullscreen::install_fullscreen_pipelines;

/// Black, a mid grey of about 18% of white in linear light, and white, as
/// sRGB bytes.
const SOURCE: [u8; 12] = [0, 0, 0, 255, 119, 119, 119, 255, 255, 255, 255, 255];

/// What the composite draws from [`SOURCE`] into an sRGB output at
/// `brightness`, or `None` without a device.
fn composite_at(brightness: f32) -> Option<Vec<u8>> {
    let gpu = acacia_gpu_test_support::linked_gpu()?;
    let mut world = World::new();
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(post_shader_library()));
    let mut graphics = Graphics::default();
    graphics.set_brightness(brightness).expect("a brightness above zero");
    world.insert_resource(graphics);
    install_fullscreen_pipelines(&mut world);

    let mut ctx = GpuGraphContext::new();
    let extent = Extent3d {
        width: 3,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = |label, usage| {
        TextureDescriptor::new(extent, TextureDimension::D2, TextureFormat::Rgba8UnormSrgb, usage).with_label(label)
    };
    let ldr = ctx.textures.create(
        &gpu,
        &texture(
            "post.gpu_test.composite_ldr",
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        ),
    );
    let output = ctx.textures.create(
        &gpu,
        &texture(
            "post.gpu_test.composite_output",
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        ),
    );
    upload_texture_2d(&gpu, ctx.textures.texture(ldr).expect("ldr texture"), 3, 1, 4, &SOURCE);

    let mut graph = RhiRenderGraph::new(3, 1);
    graph.import_texture("ldr", ldr);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, output);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
    run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
    ctx.execute(&gpu, &mut graph, &world);

    let output = ctx.textures.texture(output).expect("output texture");
    Some(block_on(&gpu, acacia_gpu::read_texture_rgba8(&gpu, output, 3, 1)))
}

/// The composite is a plain blit: its output has the bytes of its source,
/// whatever the brightness, which the output stage shows once.
#[test]
fn the_composite_shows_its_source_bytes_at_any_brightness() {
    for brightness in [1.0, 2.0] {
        let Some(pixels) = composite_at(brightness) else {
            return;
        };
        assert_eq!(pixels, SOURCE, "{brightness}");
    }
}

#[test]
fn composite_upscale_respects_nearest_sharp_bilinear_linear_and_source_uv() {
    use acacia_render::engine::{OutputUpscale, OutputUpscaleFilter};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(post_shader_library()));
    world.insert_resource(Graphics::default());
    install_fullscreen_pipelines(&mut world);

    let src_bytes: [u8; 16] = [0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255];
    let run = |out_w: u32, upscale: OutputUpscale| -> Vec<u8> {
        let mut ctx = GpuGraphContext::new();
        let ldr = ctx.textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 4,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            )
            .with_label("post.gpu_test.composite_upscale_ldr"),
        );
        let out = ctx.textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: out_w,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("post.gpu_test.composite_upscale_out"),
        );
        upload_texture_2d(&gpu, ctx.textures.texture(ldr).expect("ldr"), 4, 1, 4, &src_bytes);

        let mut graph = RhiRenderGraph::new(out_w, 1);
        graph.set_viewport_rect(0, 0, 4, 1);
        graph.set_native_output_rect(0, 0, out_w, 1);
        graph.set_output_upscale(upscale);
        graph.import_texture("ldr", ldr);
        graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, out);
        graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
        run_feature_passes(&AcaciaCompositeFeature, &mut graph, &world);
        ctx.execute(&gpu, &mut graph, &world);

        let out_tex = ctx.textures.texture(out).expect("out");
        let rgba = block_on(&gpu, acacia_gpu::read_texture_rgba8(&gpu, out_tex, out_w, 1));
        (0..out_w as usize).map(|x| rgba[x * 4]).collect()
    };

    // Integer 2x upscale (4x1 -> 8x1): Nearest and SharpBilinear match bit-for-bit, Linear bleeds.
    let nearest_2x = run(
        8,
        OutputUpscale {
            filter: OutputUpscaleFilter::Nearest,
            source_uv: [0.0, 0.0, 1.0, 1.0],
        },
    );
    let sharp_2x = run(
        8,
        OutputUpscale {
            filter: OutputUpscaleFilter::SharpBilinear,
            source_uv: [0.0, 0.0, 1.0, 1.0],
        },
    );
    let linear_2x = run(
        8,
        OutputUpscale {
            filter: OutputUpscaleFilter::Linear,
            source_uv: [0.0, 0.0, 1.0, 1.0],
        },
    );
    assert_eq!(nearest_2x, vec![0, 0, 255, 255, 0, 0, 0, 0]);
    assert_eq!(sharp_2x, nearest_2x, "SharpBilinear at integer 2x must match Nearest");
    assert!(
        linear_2x[1] > 0 && linear_2x[1] < 255 && linear_2x[4] > 0 && linear_2x[4] < 255,
        "Linear at 2x must interpolate across neighbouring texels, got {linear_2x:?}"
    );

    // Fractional 2.5x upscale of overscanned sub-rect [0.25..0.75] (texel 1 white, texel 2 black -> 5 px):
    // SharpBilinear keeps interior pixels [0, 1] crisp 255 and [3, 4] crisp 0 while blending boundary pixel [2].
    let sub_uv = [0.25, 0.0, 0.75, 1.0];
    let nearest_2_5x = run(
        5,
        OutputUpscale {
            filter: OutputUpscaleFilter::Nearest,
            source_uv: sub_uv,
        },
    );
    let sharp_2_5x = run(
        5,
        OutputUpscale {
            filter: OutputUpscaleFilter::SharpBilinear,
            source_uv: sub_uv,
        },
    );
    let linear_2_5x = run(
        5,
        OutputUpscale {
            filter: OutputUpscaleFilter::Linear,
            source_uv: sub_uv,
        },
    );
    assert_eq!(nearest_2_5x, vec![255, 255, 0, 0, 0]);
    assert_eq!(sharp_2_5x[0], 255);
    assert_eq!(sharp_2_5x[1], 255, "SharpBilinear interior pixel must stay unblurred");
    assert!(
        sharp_2_5x[2] > 100 && sharp_2_5x[2] < 220,
        "SharpBilinear boundary pixel must blend across texel edge, got {}",
        sharp_2_5x[2]
    );
    assert_eq!(sharp_2_5x[3], 0);
    assert_eq!(sharp_2_5x[4], 0);
    assert!(
        linear_2_5x[1] < 255,
        "Linear blurs interior pixel [1] below 255, got {linear_2_5x:?}"
    );
}

struct LdrSourceFeature(acacia_gpu::GpuTextureId);

impl acacia_render::AcaciaRenderFeature for LdrSourceFeature {
    fn id(&self) -> &'static str {
        "test::ldr_source"
    }

    fn event(&self) -> Option<acacia_render::RenderPassEvent> {
        Some(acacia_render::RenderPassEvent::PostProcessing)
    }

    fn name(&self) -> &str {
        "LDR source"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _| {
            graph.import_texture("ldr", self.0);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for LdrSourceFeature {
    fn produces(&self) -> Vec<acacia_render::PipelineSlot> {
        vec![acacia_render::PipelineSlot::Color("ldr".into())]
    }
}

#[test]
fn anti_aliasing_authored_as_none_smooths_edges_when_enabled_at_runtime() {
    use crate::anti_aliasing::{AcaciaAntiAliasingFeature, AntiAliasing, AntiAliasingConfig, AntiAliasingMode};
    use acacia_render::AcaciaRenderer;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(post_shader_library()));
    world.insert_resource(Graphics::default());
    world.insert_resource(AntiAliasing::default());
    install_fullscreen_pipelines(&mut world);

    const SIZE: u32 = 8;
    let mut source = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _y in 0..SIZE {
        for x in 0..SIZE {
            let v = if x < SIZE / 2 { 0 } else { 255 };
            source.extend_from_slice(&[v, v, v, 255]);
        }
    }

    let mut ctx = GpuGraphContext::new();
    let extent = Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };
    let ldr = ctx.textures.create(
        &gpu,
        &TextureDescriptor::new(
            extent,
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("post.gpu_test.aa_authored_none_ldr"),
    );
    let output = ctx.textures.create(
        &gpu,
        &TextureDescriptor::new(
            extent,
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("post.gpu_test.aa_authored_none_output"),
    );
    upload_texture_2d(&gpu, ctx.textures.texture(ldr).expect("ldr"), SIZE, SIZE, 4, &source);

    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(LdrSourceFeature(ldr)));
    pipeline.add_feature(Box::new(AcaciaAntiAliasingFeature::with_config(AntiAliasingConfig {
        mode: AntiAliasingMode::None,
        ..Default::default()
    })));
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));

    let mut render_with = |mode: Option<AntiAliasingMode>| -> Vec<u8> {
        let mut options = AntiAliasing::default();
        options.set_mode(mode);
        world.insert_resource(options);
        let mut graph = RhiRenderGraph::new(SIZE, SIZE);
        graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, output);
        graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
        pipeline.build_graph(&mut graph, &world);
        ctx.execute(&gpu, &mut graph, &world);
        let out_tex = ctx.textures.texture(output).expect("output");
        block_on(&gpu, acacia_gpu::read_texture_rgba8(&gpu, out_tex, SIZE, SIZE))
    };

    let at = |pixels: &[u8], x: u32, y: u32| pixels[((y * SIZE + x) * 4) as usize];

    let authored_off = render_with(None);
    assert_eq!(authored_off, source, "authored None leaves the crisp edge untouched");

    // With quality=2, sharpness=0.2, contrast=1.0 -> blend=0.85:
    // dark edge: linear 0.205 -> sRGB ~125; bright edge: linear 0.795 -> sRGB ~231.
    let switched_on = render_with(Some(AntiAliasingMode::Fxaa));
    let left_edge = at(&switched_on, SIZE / 2 - 1, SIZE / 2);
    let right_edge = at(&switched_on, SIZE / 2, SIZE / 2);
    assert!(
        left_edge.abs_diff(125) <= 2,
        "runtime Fxaa must smooth the dark side of the edge to ~125 sRGB (got {left_edge})"
    );
    assert!(
        right_edge.abs_diff(231) <= 2,
        "runtime Fxaa must smooth the bright side of the edge to ~231 sRGB (got {right_edge})"
    );
    assert_eq!(at(&switched_on, 0, SIZE / 2), 0, "far dark pixel stays black");
    assert_eq!(
        at(&switched_on, SIZE - 1, SIZE / 2),
        255,
        "far bright pixel stays white"
    );

    let switched_back_off = render_with(Some(AntiAliasingMode::None));
    assert_eq!(
        switched_back_off, source,
        "switching runtime mode back to None restores the unsmoothed edge"
    );
}
