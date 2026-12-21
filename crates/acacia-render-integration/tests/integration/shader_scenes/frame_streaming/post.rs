use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_gpu::{GpuDevice, GpuTextureId, TexturePool};
use acacia_material::{GpuLight3D, MAX_LIGHTS_3D};
use acacia_post::{
    AcaciaAntiAliasingFeature, AcaciaBloomFeature, AcaciaColorGradingFeature, AcaciaHiZBuildFeature, AcaciaSsaoFeature,
    AcaciaSsrFeature, AcaciaTonemapFeature, AcaciaVolumetricFeature,
};
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_render::{
    CurrentViewHistory, FrameTargetKind, RenderTargetSettings, ViewHistoryStore, ViewKey, ViewShape, ViewTarget,
};
use acacia_rhi::{BufferUsages, TextureFormat};
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;

use super::{Frames, counting_device, frame_writes};
use acacia_shader_test_support::shader_backend;

const SIZE: u32 = 64;
const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: the
/// temporal passes start on the second frame, and a backend that does not
/// report when the GPU is done with a buffer makes every copy before it reuses
/// one.
const STILL_FROM: usize = 4;
/// The light buffer the volumetric scatter reads: a header naming no lights,
/// then room for [`MAX_LIGHTS_3D`] lights.
const LIGHT_BUFFER_BYTES: u64 = 16 + (MAX_LIGHTS_3D * std::mem::size_of::<GpuLight3D>()) as u64;
const NO_LIGHTS: [u8; 16] = [0; 16];

fn post_world(gpu: &GpuDevice) -> World {
    let shaders = build_shader_library(
        &[
            ("acacia-render", acacia_render::shader_registry::SHARED_VARIANT_SETS),
            ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
            ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
        ],
        &[shader_backend(gpu)],
    )
    .expect("compile the post shader packages");
    let mut world = World::new();
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(Arc::new(shaders)));
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(second_frame_of_view());
    acacia_post::install_fullscreen_pipelines(&mut world);
    world
}

/// The history of a view on the frame after its first, which SSAO and SSR
/// keep their temporal state in: they resolve against the frame before from
/// the first frame that left them a history.
fn second_frame_of_view() -> CurrentViewHistory {
    let key = ViewKey {
        camera: None,
        kind: None,
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    };
    let shape = ViewShape {
        render_size: (SIZE, SIZE),
        output_size: (SIZE, SIZE),
        renderer: None,
    };
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    store.begin(key, shape, None, &mut pool);
    store.end_frame(&mut pool);
    store.begin(key, shape, None, &mut pool)
}

/// One frame: a scene pass that leaves the targets the post passes read, every
/// post feature, and a pass that reads what each of them produces.
fn draw(
    gpu: &GpuDevice,
    frames: &mut Frames,
    world: &World,
    features: &[Box<dyn acacia_render::engine::NativeRenderFeature>],
    target: GpuTextureId,
) {
    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.add_pass("scene", |pass| {
        pass.write_color("hdr", TextureFormat::Rgba16Float);
        pass.write_depth("depth", TextureFormat::Depth32Float);
        pass.write_color("depth_linear", TextureFormat::R32Float);
        pass.write_color("normal", TextureFormat::Rgba16Uint);
        pass.write_color("metallic_roughness", TextureFormat::Rg16Uint);
        let light_buffer_id = pass.write_buffer(
            "light_buffer",
            BufferUsages::STORAGE | BufferUsages::COPY_DST,
            LIGHT_BUFFER_BYTES,
        );
        pass.set_execute(move |ctx, res| {
            let buffer = res
                .allocations
                .buffer_handle(light_buffer_id)
                .and_then(|handle| res.buffers.get(handle).ok())
                .expect("the scene's light buffer");
            ctx.write_buffer(buffer, 0, &NO_LIGHTS);
        });
    });
    for feature in features {
        acacia_render::engine::run_feature_passes(&feature, &mut graph, world);
    }
    graph.import_texture("target", target);
    graph.add_pass("present", |pass| {
        pass.read("anti_aliased_ldr");
        pass.read("ao_blurred");
        pass.read("ssr_result");
        pass.read_buffer("hiz_pyramid");
        pass.write_color("target", TextureFormat::Rgba8Unorm);
    });
    graph.set_output("target");
    frames.execute(gpu, &mut graph, world);
}

#[test]
fn still_frames_write_no_post_parameters() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let world = post_world(&gpu);
    let features: Vec<Box<dyn acacia_render::engine::NativeRenderFeature>> = vec![
        Box::new(AcaciaHiZBuildFeature::new()),
        Box::new(AcaciaSsaoFeature::new()),
        Box::new(AcaciaVolumetricFeature::new()),
        Box::new(AcaciaSsrFeature::new()),
        Box::new(AcaciaBloomFeature::new()),
        Box::new(AcaciaColorGradingFeature::new()),
        Box::new(AcaciaTonemapFeature::new()),
        Box::new(AcaciaAntiAliasingFeature::new()),
    ];
    let mut frames = Frames::default();
    let target = frames.target(&gpu, SIZE, TextureFormat::Rgba8Unorm);
    let written = frame_writes(&gpu, FRAMES, || {
        draw(&gpu, &mut frames, &world, &features, target);
    });

    // The first frame writes the scene's light header and the parameters of
    // every post pass: at least one HiZ level for each pyramid, one block for
    // SSAO, SSR, colour grading, tone mapping and anti-aliasing, and three
    // each for the volumetrics and bloom.
    assert!(written[0].total().0 >= 14, "{written:?}");
    // From then on the parameters do not change, so only the scene writes.
    for (index, frame) in written.iter().enumerate().skip(STILL_FROM) {
        assert_eq!(frame.total(), (1, NO_LIGHTS.len() as u64), "frame {index}: {written:?}");
    }
}
