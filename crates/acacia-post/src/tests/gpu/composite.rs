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
