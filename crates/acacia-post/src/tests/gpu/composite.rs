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
