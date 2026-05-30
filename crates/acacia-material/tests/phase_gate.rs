//! Phase gate integration tests for phases 6g (render infrastructure)
//! and 7d (unlit rendering).

use acacia_core::AssetId;
use acacia_material::features::{
    CompositeFeature, OpaqueUnlitFeature, TonemapFeature, TransparentFeature,
};
use acacia_material::{
    create_white_fallback_texture, AlphaMode, CameraUniformBuffer, CameraUniforms, DrawLists,
    FullscreenPipelineRes, MaterialStore, SkyboxPipelineRes, UnlitMaterial, UnlitPipelineRes,
};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{Frustum, MaterialId, RenderFeature, RenderPipeline, VisibilityBitset};

use acacia_ecs::World;

// ---------------------------------------------------------------------------
// Phase 6g: Render infrastructure
// ---------------------------------------------------------------------------

#[test]
fn camera_uniforms_size_is_304() {
    assert_eq!(
        std::mem::size_of::<CameraUniforms>(),
        304,
        "CameraUniforms must be exactly 304 bytes to match WGSL std140 layout"
    );
}

#[test]
fn camera_uniforms_alignment_multiple_of_16() {
    assert_eq!(
        std::mem::size_of::<CameraUniforms>() % 16,
        0,
        "CameraUniforms size must be a multiple of 16 for std140 alignment"
    );
}

#[test]
fn material_store_insert_and_get_typed() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(
        id,
        UnlitMaterial {
            base_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );

    let got = store.get::<UnlitMaterial>(id);
    assert!(got.is_some(), "should retrieve an inserted UnlitMaterial");
    assert_eq!(got.unwrap().base_color, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn material_store_get_wrong_type_returns_none() {
    // Define a second material type to test type safety.
    use std::any::Any;
    struct DummyMaterial;
    impl acacia_material::material::Material for DummyMaterial {
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
        fn pipeline_kind(&self) -> acacia_material::MaterialPipelineKind {
            acacia_material::MaterialPipelineKind::Unlit
        }
        fn alpha_mode(&self) -> AlphaMode {
            AlphaMode::Opaque
        }
    }

    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(
        id,
        UnlitMaterial {
            base_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    );

    assert!(
        store.get::<DummyMaterial>(id).is_none(),
        "getting a material as the wrong type must return None"
    );
}

#[test]
fn frustum_culling_sphere_inside() {
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let frustum = Frustum::from_view_proj(proj * view);

    assert!(
        frustum.contains_sphere(glam::Vec3::ZERO, 1.0),
        "a sphere at the origin should be inside a frustum looking at the origin from z=5"
    );
}

#[test]
fn frustum_culling_sphere_outside() {
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let frustum = Frustum::from_view_proj(proj * view);

    assert!(
        !frustum.contains_sphere(glam::Vec3::new(200.0, 0.0, 0.0), 1.0),
        "a sphere 200 units to the right should be outside the frustum"
    );
}

#[test]
fn visibility_bitset_set_test_clear() {
    let mut bits = VisibilityBitset::new();
    bits.resize(128);

    bits.set(63, true);
    bits.set(64, true);

    assert!(
        bits.test(63),
        "bit 63 (last bit of first word) should be set"
    );
    assert!(
        bits.test(64),
        "bit 64 (first bit of second word) should be set"
    );
    assert!(!bits.test(65), "bit 65 should not be set");

    // Clear all bits, then verify 63 is no longer set.
    bits.clear();
    assert!(!bits.test(63), "bit 63 should be cleared after clear()");
    assert!(!bits.test(64), "bit 64 should be cleared after clear()");
}

#[test]
fn visibility_bitset_individual_clear() {
    let mut bits = VisibilityBitset::new();
    bits.resize(128);

    bits.set(63, true);
    bits.set(64, true);
    assert!(bits.test(63));

    // Clear only bit 63 by setting it to false.
    bits.set(63, false);
    assert!(!bits.test(63), "bit 63 should be cleared individually");
    assert!(bits.test(64), "bit 64 should still be set");
}

#[test]
fn draw_lists_empty() {
    let lists = DrawLists::new();
    assert!(lists.unlit.is_empty(), "unlit draw list should start empty");
    assert!(lists.lit.is_empty(), "lit draw list should start empty");
    assert!(
        lists.gbuffer.is_empty(),
        "gbuffer draw list should start empty"
    );
    assert!(
        lists.transparent.is_empty(),
        "transparent draw list should start empty"
    );
}

// ---------------------------------------------------------------------------
// Phase 7d: Unlit rendering
// ---------------------------------------------------------------------------

#[test]
fn render_pipeline_validates_with_unlit_features() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_material::GBufferFeature));
    pipeline.add_feature(Box::new(acacia_material::DeferredLightingFeature));
    pipeline.add_feature(Box::new(OpaqueUnlitFeature));
    pipeline.add_feature(Box::new(TransparentFeature));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn frame_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec!["unlit_forward", "transparent", "tonemap", "composite"],
        "compiled pass order must match the feature build order"
    );
}

#[test]
fn forward_plus_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_material::ForwardPlusLightingFeature::new().build(&mut graph, &world);
    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("forward-plus graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "forward_plus_lighting",
            "unlit_forward",
            "transparent",
            "tonemap",
            "composite",
        ]
    );
}

#[test]
fn deferred_decal_post_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_material::GBufferFeature.build(&mut graph, &world);
    acacia_post::DepthCopyFeature.build(&mut graph, &world);
    acacia_material::DecalFeature.build(&mut graph, &world);
    acacia_post::SsaoFeature::new().build(&mut graph, &world);
    acacia_material::DeferredLightingFeature.build(&mut graph, &world);
    OpaqueUnlitFeature.build(&mut graph, &world);
    acacia_material::SkyboxFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    acacia_post::BloomFeature::new().build(&mut graph, &world);
    acacia_post::ColorGradingFeature::new().build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    acacia_post::AntiAliasingFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("deferred graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "gbuffer",
            "depth_copy",
            "decals",
            "ssao",
            "ssao_blur",
            "deferred_lighting",
            "unlit_forward",
            "skybox",
            "transparent",
            "bloom_prefilter",
            "bloom_blur",
            "bloom_combine",
            "color_grading",
            "tonemap",
            "anti_aliasing",
            "composite",
        ]
    );
}

#[test]
fn no_camera_empty_world_no_crash() {
    // An empty world has no Camera component. Building the graph and compiling
    // must not panic.
    let mut graph = RenderGraph::new(64, 64);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("should compile with empty world (no camera)");
    assert_eq!(compiled.pass_order.len(), 4);
}

// ---------------------------------------------------------------------------
// GPU integration: full 3-pass unlit pipeline (Phases 2+3)
// ---------------------------------------------------------------------------

fn try_init_gpu() -> Option<&'static acacia_gpu::GpuDevice> {
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<acacia_gpu::GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match acacia_gpu::GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &mut acacia_gpu::TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
) -> acacia_gpu::TextureHandle {
    textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn fill_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
    color: [u8; 4],
) {
    let mut data = vec![0u8; (width * height * 4) as usize];
    for pixel in data.chunks_exact_mut(4) {
        pixel.copy_from_slice(&color);
    }
    textures
        .write(
            gpu,
            handle,
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
}

fn read_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut result = vec![0u8; (width * height * 4) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        let src_end = src_start + unpadded_bytes_per_row as usize;
        let dst_start = row * unpadded_bytes_per_row as usize;
        let dst_end = dst_start + unpadded_bytes_per_row as usize;
        result[dst_start..dst_end].copy_from_slice(&mapped[src_start..src_end]);
    }
    result
}

fn read_depth32_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("depth_readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::DepthOnly,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut result = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        let dst_start = row * width as usize;
        for column in 0..width as usize {
            let offset = src_start + column * 4;
            result[dst_start + column] = f32::from_ne_bytes([
                mapped[offset],
                mapped[offset + 1],
                mapped[offset + 2],
                mapped[offset + 3],
            ]);
        }
    }
    result
}

fn pixel_at(data: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    [
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ]
}

fn assert_pixel_near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    for channel in 0..4 {
        let delta = actual[channel].abs_diff(expected[channel]);
        assert!(
            delta <= tolerance,
            "channel {channel}: expected {expected:?}, got {actual:?}, delta {delta}"
        );
    }
}

#[test]
fn gpu_shadow_csm_clears_atlas_depth_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let shadow_atlas = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "shadow_atlas_readback",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let world = World::new();
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    acacia_material::ShadowFeature.build(&mut graph, &world);
    graph.set_output("shadow_atlas");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("shadow atlas graph should execute");

    let depths = read_depth32_texture(gpu, &textures, shadow_atlas, width, height);
    let center = depths[((height / 2) * width + width / 2) as usize];
    assert!(
        (center - 1.0).abs() < 0.0001,
        "expected cleared shadow atlas depth to be 1.0, got {center}"
    );
}

#[test]
fn arp_graph_smoke_common_view_sizes() {
    let sizes = [(320, 180), (1280, 720), (1920, 1080)];

    for (width, height) in sizes {
        let world = World::new();

        let mut forward = RenderGraph::new(width, height);
        OpaqueUnlitFeature.build(&mut forward, &world);
        acacia_material::SkyboxFeature.build(&mut forward, &world);
        TransparentFeature.build(&mut forward, &world);
        TonemapFeature::new().build(&mut forward, &world);
        forward.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut forward, &world);
        forward.set_output("swapchain");
        let compiled = forward.compile().expect("forward ARP graph should compile");
        let names = compiled_pass_names(&forward, &compiled);
        assert_eq!(
            names,
            vec![
                "unlit_forward",
                "skybox",
                "transparent",
                "tonemap",
                "composite",
            ],
            "forward ARP graph changed at {width}x{height}"
        );

        let mut forward_plus = RenderGraph::new(width, height);
        acacia_material::ForwardPlusLightingFeature::new().build(&mut forward_plus, &world);
        OpaqueUnlitFeature.build(&mut forward_plus, &world);
        acacia_material::SkyboxFeature.build(&mut forward_plus, &world);
        TransparentFeature.build(&mut forward_plus, &world);
        TonemapFeature::new().build(&mut forward_plus, &world);
        forward_plus.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut forward_plus, &world);
        forward_plus.set_output("swapchain");
        let compiled = forward_plus
            .compile()
            .expect("Forward Plus ARP graph should compile");
        let names = compiled_pass_names(&forward_plus, &compiled);
        assert_eq!(
            names,
            vec![
                "forward_plus_lighting",
                "unlit_forward",
                "skybox",
                "transparent",
                "tonemap",
                "composite",
            ],
            "Forward Plus ARP graph changed at {width}x{height}"
        );

        let mut deferred = RenderGraph::new(width, height);
        acacia_material::GBufferFeature.build(&mut deferred, &world);
        acacia_post::DepthCopyFeature.build(&mut deferred, &world);
        acacia_material::DecalFeature.build(&mut deferred, &world);
        acacia_post::SsaoFeature::new().build(&mut deferred, &world);
        acacia_material::DeferredLightingFeature.build(&mut deferred, &world);
        OpaqueUnlitFeature.build(&mut deferred, &world);
        acacia_material::SkyboxFeature.build(&mut deferred, &world);
        TransparentFeature.build(&mut deferred, &world);
        acacia_post::BloomFeature::new().build(&mut deferred, &world);
        acacia_post::ColorGradingFeature::new().build(&mut deferred, &world);
        TonemapFeature::new().build(&mut deferred, &world);
        acacia_post::AntiAliasingFeature::new().build(&mut deferred, &world);
        deferred.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut deferred, &world);
        deferred.set_output("swapchain");
        let compiled = deferred
            .compile()
            .expect("deferred ARP graph should compile");
        let names = compiled_pass_names(&deferred, &compiled);
        assert_eq!(
            names,
            vec![
                "gbuffer",
                "depth_copy",
                "decals",
                "ssao",
                "ssao_blur",
                "deferred_lighting",
                "unlit_forward",
                "skybox",
                "transparent",
                "bloom_prefilter",
                "bloom_blur",
                "bloom_combine",
                "color_grading",
                "tonemap",
                "anti_aliasing",
                "composite",
            ],
            "deferred ARP graph changed at {width}x{height}"
        );
    }
}

#[test]
fn gpu_composite_respects_viewport_rect_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let ldr = create_rgba8_texture(
        gpu,
        &mut textures,
        "viewport_ldr",
        width,
        height,
        wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let output = create_rgba8_texture(
        gpu,
        &mut textures,
        "viewport_output",
        width,
        height,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));

    let mut graph = RenderGraph::new(width, height);
    graph.set_viewport_rect(16, 16, 32, 32);
    graph.set_clear_color(wgpu::Color::WHITE);
    graph.import_texture("ldr", ldr);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("composite viewport graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    assert_pixel_near(pixel_at(&pixels, width, 8, 8), [255, 255, 255, 255], 2);
    assert_pixel_near(pixel_at(&pixels, width, 32, 32), [0, 0, 0, 255], 2);
    assert_pixel_near(pixel_at(&pixels, width, 56, 56), [255, 255, 255, 255], 2);
}

#[test]
fn gpu_skybox_renders_cubemap_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let target_settings = acacia_render::RenderTargetSettings {
        hdr_format: wgpu::TextureFormat::Rgba16Float,
        ldr_format: wgpu::TextureFormat::Rgba8Unorm,
        depth_format: wgpu::TextureFormat::Depth32Float,
        sample_count: 1,
        ..acacia_render::RenderTargetSettings::default()
    };
    let output = create_rgba8_texture(
        gpu,
        &mut textures,
        "skybox_output",
        width,
        height,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let view = glam::Mat4::IDENTITY;
    let proj = glam::Mat4::IDENTITY;
    let view_proj = proj * view;
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: [0.0, 0.0, 0.0],
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    let cube_texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("green_skybox_cube"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for face in 0..6 {
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &cube_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &[0, 255, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    let cube_view = cube_texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("green_skybox_cube_view"),
        dimension: Some(wgpu::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });

    let skybox_res = SkyboxPipelineRes::new(
        gpu,
        bind_groups.get_layout(camera_ub.layout).unwrap(),
        &cube_view,
        1.0,
        &target_settings,
    );
    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(skybox_res);
    world.insert_resource(acacia_render::skybox::Skybox {
        cubemap: acacia_gpu::TextureHandle::PLACEHOLDER,
        intensity: 1.0,
        enabled: true,
    });
    world.insert_resource(acacia_render::camera::CurrentRenderCameraOutput {
        clear_mode: acacia_render::CameraClearMode::Skybox,
        clears_color: true,
        clears_depth: true,
        draws_skybox: true,
    });
    world.insert_resource(FullscreenPipelineRes::new(gpu));

    let mut graph = RenderGraph::new(width, height);
    graph.add_pass("camera_target", |b| {
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    acacia_material::SkyboxFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("skybox graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    let center = pixel_at(&pixels, width, width / 2, height / 2);
    assert!(
        center[1] > 80
            && center[1] > center[0].saturating_add(40)
            && center[1] > center[2].saturating_add(40),
        "expected green skybox pixel, got {center:?}"
    );
}

#[test]
fn gpu_full_pipeline_renders_nonblack() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let mut samplers = acacia_gpu::SamplerCache::new();

    let white_fallback = create_white_fallback_texture(gpu, &mut textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("material_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        },
    );

    // 1. Camera uniform buffer
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);

    // 2. Upload camera uniforms (perspective, looking at origin from z=5)
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: inv_view_proj.to_cols_array_2d(),
        camera_position: [0.0, 0.0, 5.0],
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    // 3. Bind group layouts and pipeline resources
    let model_bg_layout = acacia_material::create_model_bind_group_layout(gpu, &mut bind_groups);
    let target_settings = acacia_render::RenderTargetSettings::default();
    let unlit_pipeline_res = UnlitPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        model_bg_layout,
        &target_settings,
    );
    let fullscreen_pipeline_res = FullscreenPipelineRes::new(gpu);

    // 4. Create a simple triangle mesh (position + normal + uv + color = 48 bytes/vertex)
    let positions: [[f32; 3]; 3] = [[2.0, 2.0, 0.0], [2.5, 2.0, 0.0], [2.25, 2.5, 0.0]];
    let override_positions: [[f32; 3]; 3] = [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.0, 0.5, 0.0]];
    let normals: [[f32; 3]; 3] = [[0.0, 0.0, 1.0]; 3];
    let uvs: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
    let indices: [u32; 3] = [0, 1, 2];

    let mut vertex_data = Vec::new();
    for i in 0..3 {
        vertex_data.extend_from_slice(bytemuck::bytes_of(&positions[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&normals[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 1.0, 1.0, 1.0]));
    }

    let vertex_buffer =
        buffers.create_init(gpu, "test_vb", &vertex_data, wgpu::BufferUsages::VERTEX);
    let mut override_vertex_data = Vec::new();
    for i in 0..3 {
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&override_positions[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&normals[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 1.0, 1.0, 1.0]));
    }
    let override_vertex_buffer = buffers.create_init(
        gpu,
        "test_override_vb",
        &override_vertex_data,
        wgpu::BufferUsages::VERTEX,
    );
    let index_data = bytemuck::cast_slice::<u32, u8>(&indices);
    let index_buffer = buffers.create_init(gpu, "test_ib", index_data, wgpu::BufferUsages::INDEX);

    let gpu_mesh = acacia_render::GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: 3,
        index_count: 3,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };

    // 5. Create material bind groups: opaque red and transparent green.
    let opaque_mat = UnlitMaterial {
        base_color: [1.0, 0.0, 0.0, 1.0],
        ..Default::default()
    };
    let transparent_mat = UnlitMaterial {
        base_color: [0.0, 1.0, 0.0, 0.5],
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    let mat_bg_layout = unlit_pipeline_res.material_bg_layout;
    let (_opaque_mat_buf, opaque_mat_bg) = opaque_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );
    let (_transparent_mat_buf, transparent_mat_bg) = transparent_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );

    // 6. Create model bind groups. The transparent triangle is slightly closer
    // to the camera so it passes the depth test without writing depth.
    let opaque_model = glam::Mat4::IDENTITY;
    let (_opaque_model_buf, opaque_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &opaque_model,
    );
    let transparent_model = glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, 0.1));
    let (_transparent_model_buf, transparent_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &transparent_model,
    );

    // 7. Build draw lists for the opaque and transparent passes.
    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(acacia_material::DrawCommand {
        entity_index: 0,
        gpu_mesh: gpu_mesh.clone(),
        vertex_buffer_override: Some(override_vertex_buffer),
        model_matrix: opaque_model,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            acacia_material::MaterialPassMask::FORWARD,
            opaque_mat_bg,
        ),
        model_bind_group: opaque_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Unlit,
        material_passes: acacia_material::MaterialPassMask::FORWARD,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
    });
    let transparent_passes = acacia_material::MaterialPassMask::FORWARD
        .union(acacia_material::MaterialPassMask::TRANSPARENT);
    draw_lists.transparent.push(acacia_material::DrawCommand {
        entity_index: 1,
        gpu_mesh,
        vertex_buffer_override: Some(override_vertex_buffer),
        model_matrix: transparent_model,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            transparent_passes,
            transparent_mat_bg,
        ),
        model_bind_group: transparent_model_bg,
        alpha_mode: AlphaMode::Blend,
        pipeline_kind: acacia_material::MaterialPipelineKind::Unlit,
        material_passes: transparent_passes,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::encode_transparent(0, 1, 0.0, 1),
    });

    // 8. Insert resources into ECS World
    let mut world = World::new();
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline_res);
    world.insert_resource(fullscreen_pipeline_res);
    world.insert_resource(draw_lists);

    // 9. Create output texture (Rgba8UnormSrgb, 64x64)
    let width = 64u32;
    let height = 64u32;
    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "swapchain",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // 10. Build and execute the visible ARP path.
    let mut graph = RenderGraph::new(width, height);
    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", output_handle);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("render graph execution should succeed");

    // 11. Readback pixels and verify at least some are non-black
    let bytes_per_row = width * 4;
    let total_bytes = (bytes_per_row * height) as u64;

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(output_handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let data = slice.get_mapped_range();
    let nonblack_count = data
        .chunks(4)
        .filter(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        .count();
    let center = pixel_at(&data, width, width / 2, height / 2);
    let corner = pixel_at(&data, width, 4, 4);

    assert!(
        nonblack_count > 0,
        "expected at least some non-black pixels from the test triangles, but all {} pixels were black",
        data.len() / 4
    );
    assert!(
        center[0] > 50 && center[1] > 50 && center[2] < 40,
        "expected center pixel to show transparent green blended over opaque red, got {center:?}"
    );
    assert_pixel_near(corner, [0, 0, 0, 255], 3);
}
