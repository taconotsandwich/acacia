//! The composite blit drawn on a device at the frame's `Graphics`
//! brightness.

use acacia_ecs::World;
use acacia_render::engine::{RhiRenderGraph, run_feature_passes};
use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, Graphics};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};
use acacia_shader::ShaderVariantCache;

use super::{GpuGraphContext, block_on, post_shader_library, upload_texture_2d};
use crate::composite::AcaciaCompositeFeature;
use crate::fullscreen::install_fullscreen_pipelines;

/// Black, a mid grey of about 18% of white in linear light, and white, as
/// sRGB bytes. The grey's value at brightness 2 lies near the middle of its
/// byte, away from where a rounding could go either way.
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

/// The sRGB byte the composite's formula gives `byte` at `brightness`: the
/// colour decoded to linear light, raised to `1 / brightness` and encoded.
fn formula(byte: u8, brightness: f64) -> u8 {
    let encoded = f64::from(byte) / 255.0;
    let linear = if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    };
    let shown = linear.powf(brightness.recip());
    let encoded = if shown <= 0.003_130_8 {
        shown * 12.92
    } else {
        1.055 * shown.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

/// The composite drew a plain blit before it took the brightness, so at
/// brightness 1 its output has the bytes of its source.
#[test]
fn the_composite_at_brightness_one_shows_its_source_bytes() {
    let Some(pixels) = composite_at(1.0) else {
        return;
    };
    assert_eq!(pixels, SOURCE);
}

#[test]
fn the_composite_at_brightness_two_lifts_the_mid_grey_and_keeps_black_and_white() {
    let Some(pixels) = composite_at(2.0) else {
        return;
    };
    let grey = formula(119, 2.0);
    assert_eq!(grey, 175);
    assert_eq!(pixels, [0, 0, 0, 255, grey, grey, grey, 255, 255, 255, 255, 255]);
}
