//! Proves the hot post-processing pipelines are built ONCE and reused across
//! frames, rather than recompiled every frame as they were before the cache.
//!
//! Each phase reuses a *single* feature instance (mirroring production, where the
//! `RenderPipeline` resource holds the feature across frames and calls `build`
//! every frame) and executes the render graph for several frames. The shared
//! [`acacia_post::pipeline_cache::BUILD_COUNT`] counter -- incremented only on
//! the cold build path, never on a cache hit -- must advance by the feature's
//! one-time bundle build, independent of the frame count. A per-frame-recompiling
//! feature would advance it once per frame instead.
//!
//! The four phases run in a single sequential test so the process-wide build
//! counter is read deterministically (no cross-test parallelism). The frames
//! execute real GPU passes (the test skips cleanly with no adapter), so they
//! also confirm the cached pipelines drive valid draws/dispatches.

use std::sync::atomic::Ordering;
use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureDimension, TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{CompositeFeature, FullscreenPipelineRes, TonemapFeature};
use acacia_post::pipeline_cache::BUILD_COUNT;
use acacia_post::{
    BloomConfig, BloomFeature, ColorGradingConfig, ColorGradingFeature, ColorGradingMode,
    SsaoConfig, SsaoFeature, SsrConfig, SsrFeature,
};
use acacia_render::{RenderFeature, RenderGraph, RenderTargetSettings};

const W: u32 = 64;
const H: u32 = 64;
const FRAMES: u64 = 8;

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| GpuDevice::new(None).ok()).as_ref()
}

fn output_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label: "reuse_out",
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    )
}

fn hdr_settings() -> RenderTargetSettings {
    RenderTargetSettings {
        hdr_format: wgpu::TextureFormat::Rgba16Float,
        ldr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    }
}

/// Build `build_feature`'s passes into a fresh graph and execute it once.
/// `build_feature` adds the feature-under-test's passes (the same persistent
/// instance each call) plus the inputs it needs; the harness wires tonemap +
/// composite to the output.
fn run_frame(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    output: TextureHandle,
    world: &World,
    build_feature: &mut dyn FnMut(&mut RenderGraph, &World),
) {
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let mut graph = RenderGraph::new(W, H);
    graph.set_clear_color(wgpu::Color {
        r: 0.6,
        g: 0.6,
        b: 0.6,
        a: 1.0,
    });
    build_feature(&mut graph, world);
    TonemapFeature::new().build(&mut graph, world);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            world,
        )
        .expect("reuse frame executes");
}

/// Execute `FRAMES` frames driving `build_feature` (a single persistent feature
/// instance), and return how many pipeline-bundle builds occurred across all of
/// them.
fn builds_over_frames(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    output: TextureHandle,
    world: &World,
    mut build_feature: impl FnMut(&mut RenderGraph, &World),
) -> u64 {
    let before = BUILD_COUNT.load(Ordering::Relaxed);
    for _ in 0..FRAMES {
        run_frame(gpu, textures, output, world, &mut build_feature);
    }
    BUILD_COUNT.load(Ordering::Relaxed) - before
}

#[test]
fn hot_post_pipelines_build_once_across_frames() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let output = output_texture(gpu, &mut textures);

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));
    world.insert_resource(hdr_settings());

    // --- Bloom: one persistent instance, three pipelines in one bundle. ---
    let bloom = BloomFeature::with_config(BloomConfig {
        enabled: true,
        threshold: 0.5,
        intensity: 1.0,
        scatter: 1.0,
        max_iterations: 2,
    });
    let bloom_builds = builds_over_frames(gpu, &mut textures, output, &world, |graph, w| {
        graph.add_pass("hdr_source", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        bloom.build(graph, w);
    });
    assert_eq!(
        bloom_builds, 1,
        "bloom should build its pipeline bundle once across {FRAMES} frames \
         (was 3 module recompiles PER frame before the cache), got {bloom_builds}"
    );

    // --- Color grading: one persistent instance, one pipeline. ---
    let grading = ColorGradingFeature::with_config(ColorGradingConfig {
        mode: ColorGradingMode::Simple,
        post_exposure: 1.0,
        contrast: 1.0,
        saturation: 1.0,
        temperature: 0.0,
        tint: 0.0,
    });
    let grading_builds = builds_over_frames(gpu, &mut textures, output, &world, |graph, w| {
        graph.add_pass("hdr_source", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        grading.build(graph, w);
    });
    assert_eq!(
        grading_builds, 1,
        "color grading should build its pipeline once across {FRAMES} frames, got {grading_builds}"
    );

    // --- SSAO: one persistent instance, ssao + ssao_blur in one bundle. ---
    let ssao = SsaoFeature::with_config(SsaoConfig::default());
    let ssao_builds = builds_over_frames(gpu, &mut textures, output, &world, |graph, w| {
        graph.add_compute_pass("depth_copy", |b| {
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
        });
        graph.add_pass("gbuffer", |b| {
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        ssao.build(graph, w);
        // Consumer that keeps ao_blurred + hdr live through to tonemap.
        graph.add_pass("apply_ao", |b| {
            b.read("ao_blurred");
            b.read("hdr");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
    });
    assert_eq!(
        ssao_builds, 1,
        "ssao should build its pipeline bundle once across {FRAMES} frames \
         (was 2 module recompiles PER frame before the cache), got {ssao_builds}"
    );

    // --- SSR: one persistent instance, ssr + ssr_composite in one bundle. ---
    let ssr = SsrFeature::with_config(SsrConfig::default());
    let ssr_builds = builds_over_frames(gpu, &mut textures, output, &world, |graph, w| {
        graph.add_compute_pass("depth_copy", |b| {
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
        });
        graph.add_pass("gbuffer", |b| {
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);
        });
        graph.add_pass("deferred_lighting", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        ssr.build(graph, w);
    });
    assert_eq!(
        ssr_builds, 1,
        "ssr should build its pipeline bundle once across {FRAMES} frames \
         (was 2 module recompiles PER frame before the cache), got {ssr_builds}"
    );
}
