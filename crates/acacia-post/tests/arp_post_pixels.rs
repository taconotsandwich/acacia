use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureDimension, TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{CompositeFeature, FullscreenPipelineRes, TonemapFeature};
use acacia_post::{
    AntiAliasingConfig, AntiAliasingFeature, AntiAliasingMode, BloomConfig, BloomFeature,
    ColorGradingConfig, ColorGradingFeature, ColorGradingMode,
};
use acacia_render::{RenderFeature, RenderGraph, RenderTargetSettings};

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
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
            eprintln!("skipping post pixel test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_output_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label: "post_output",
            size: wgpu::Extent3d {
                width,
                height,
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

fn create_ldr_input_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label: "post_ldr_input",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    )
}

fn fill_vertical_edge_texture(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) {
    let mut data = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            let color = if x < width / 2 { 0 } else { 255 };
            data[offset..offset + 4].copy_from_slice(&[color, color, color, 255]);
        }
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
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("post_readback_staging"),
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

fn pixel_at(data: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    [
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ]
}

fn luma(pixel: [u8; 4]) -> u16 {
    (u16::from(pixel[0]) + u16::from(pixel[1]) + u16::from(pixel[2])) / 3
}

fn render_post_luma(gpu: &GpuDevice, post_exposure: f32) -> u16 {
    let width = 64u32;
    let height = 64u32;
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    let output = create_output_texture(gpu, &mut textures, width, height);

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));
    world.insert_resource(RenderTargetSettings {
        hdr_format: wgpu::TextureFormat::Rgba16Float,
        ldr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    });

    let mut graph = RenderGraph::new(width, height);
    graph.set_clear_color(wgpu::Color {
        r: 0.18,
        g: 0.18,
        b: 0.18,
        a: 1.0,
    });
    graph.add_pass("hdr_source", |b| {
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
    });
    ColorGradingFeature::with_config(ColorGradingConfig {
        mode: ColorGradingMode::Simple,
        post_exposure,
        contrast: 1.0,
        saturation: 1.0,
        temperature: 0.0,
        tint: 0.0,
    })
    .build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("post stack graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    luma(pixel_at(&pixels, width, width / 2, height / 2))
}

fn render_bloom_luma(gpu: &GpuDevice, intensity: f32) -> u16 {
    let width = 64u32;
    let height = 64u32;
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    let output = create_output_texture(gpu, &mut textures, width, height);

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));
    world.insert_resource(RenderTargetSettings {
        hdr_format: wgpu::TextureFormat::Rgba16Float,
        ldr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    });

    let mut graph = RenderGraph::new(width, height);
    graph.set_clear_color(wgpu::Color {
        r: 0.75,
        g: 0.75,
        b: 0.75,
        a: 1.0,
    });
    graph.add_pass("hdr_source", |b| {
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
    });
    if intensity > 0.0 {
        BloomFeature::with_config(BloomConfig {
            enabled: true,
            threshold: 0.5,
            intensity,
            scatter: 1.0,
            max_iterations: 2,
        })
        .build(&mut graph, &world);
    }
    TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("bloom post graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    luma(pixel_at(&pixels, width, width / 2, height / 2))
}

#[test]
fn gpu_color_grading_exposure_changes_tonemapped_pixels() {
    let Some(gpu) = try_init_gpu() else { return };

    let normal = render_post_luma(gpu, 0.0);
    let boosted = render_post_luma(gpu, 2.0);

    assert!(
        boosted > normal + 20,
        "expected exposure boost to brighten pixels, normal={normal}, boosted={boosted}"
    );
}

#[test]
fn gpu_bloom_increases_tonemapped_luma() {
    let Some(gpu) = try_init_gpu() else { return };

    let without_bloom = render_bloom_luma(gpu, 0.0);
    let with_bloom = render_bloom_luma(gpu, 1.5);

    assert!(
        with_bloom > without_bloom + 10,
        "expected bloom to brighten pixels, without={without_bloom}, with={with_bloom}"
    );
}

#[test]
fn gpu_fxaa_filters_hard_ldr_edge() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    let ldr = create_ldr_input_texture(gpu, &mut textures, width, height);
    let output = create_output_texture(gpu, &mut textures, width, height);
    fill_vertical_edge_texture(gpu, &textures, ldr, width, height);

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));
    world.insert_resource(RenderTargetSettings {
        ldr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    });

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    AntiAliasingFeature::with_config(AntiAliasingConfig {
        mode: AntiAliasingMode::Fxaa,
        quality: 5,
        sharpness: 0.0,
    })
    .build(&mut graph, &world);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("anti-aliasing post graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    let black_region = pixel_at(&pixels, width, 8, height / 2);
    let filtered_edge = pixel_at(&pixels, width, width / 2 - 1, height / 2);

    assert!(
        black_region[0] < 5 && black_region[1] < 5 && black_region[2] < 5,
        "expected black region to stay black, got {black_region:?}"
    );
    assert!(
        filtered_edge[0] > 20 && filtered_edge[0] < 140,
        "expected FXAA to soften the black side of the edge, got {filtered_edge:?}"
    );
}
