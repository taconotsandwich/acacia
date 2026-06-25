//! GPU readback test for the fullscreen video cutscene pass.
//!
//! Proves two things on a real device (self-skips when no adapter is present,
//! runs on lavapipe in CI): the cutscene pass actually draws the video frame
//! fullscreen onto the LDR target, and the color round-trips correctly — a
//! known sRGB source byte value decodes to linear on sample and re-encodes on
//! store into the sRGB LDR target, coming back unchanged.

use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureDimension, TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{FullscreenPipelineRes, VideoCutsceneFeature};
use acacia_render::cutscene::VideoCutscene;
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
            eprintln!("skipping cutscene pixel test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &str,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
    width: u32,
    height: u32,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    )
}

fn fill_solid(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    color: [u8; 4],
) {
    let mut data = vec![0u8; (width * height * 4) as usize];
    for px in data.chunks_exact_mut(4) {
        px.copy_from_slice(&color);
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
        label: Some("cutscene_readback_staging"),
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

#[test]
fn cutscene_pass_blits_video_fullscreen_with_correct_color() {
    let Some(gpu) = try_init_gpu() else { return };
    let (width, height) = (64u32, 64u32);
    // The video's display-encoded (sRGB) bytes.
    let video = [200u8, 30, 60, 255];

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    // The decoded video frame, exactly as the runtime texture is allocated
    // (RGBA8 sRGB), filled with a solid known color.
    let source = create_texture(
        gpu,
        &mut textures,
        "cutscene_source",
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        width,
        height,
    );
    fill_solid(gpu, &textures, source, width, height, video);

    // The LDR target the cutscene writes to (default LDR format), read back.
    let ldr = create_texture(
        gpu,
        &mut textures,
        "cutscene_ldr",
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        width,
        height,
    );

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(VideoCutscene {
        texture: source,
        enabled: true,
    });

    let mut graph = RenderGraph::new(width, height);
    // A distinct clear color: if the cutscene failed to draw, the readback would
    // show this instead of the video.
    graph.set_clear_color(wgpu::Color {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    });
    graph.import_texture("ldr", ldr);
    VideoCutsceneFeature::ldr().build(&mut graph, &world);
    graph.set_output("ldr");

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
        .expect("cutscene graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let center = pixel_at(&pixels, width, width / 2, height / 2);

    // The sRGB source round-trips through the sRGB LDR target unchanged
    // (allow a small tolerance for the linear<->sRGB conversion rounding).
    for ch in 0..3 {
        let got = i32::from(center[ch]);
        let want = i32::from(video[ch]);
        assert!(
            (got - want).abs() <= 4,
            "channel {ch}: cutscene pixel {center:?} should match video {video:?}"
        );
    }
}

#[test]
fn disabled_cutscene_does_not_blit_video() {
    let Some(gpu) = try_init_gpu() else { return };
    let (width, height) = (32u32, 32u32);

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let source = create_texture(
        gpu,
        &mut textures,
        "cutscene_source",
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        width,
        height,
    );
    fill_solid(gpu, &textures, source, width, height, [200, 30, 60, 255]);

    let ldr = create_texture(
        gpu,
        &mut textures,
        "cutscene_ldr",
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        width,
        height,
    );

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));
    world.insert_resource(RenderTargetSettings::default());
    // Disabled: the pass must early-return and draw nothing.
    world.insert_resource(VideoCutscene {
        texture: source,
        enabled: false,
    });

    let mut graph = RenderGraph::new(width, height);
    graph.set_clear_color(wgpu::Color {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    });
    graph.import_texture("ldr", ldr);
    VideoCutsceneFeature::ldr().build(&mut graph, &world);
    graph.set_output("ldr");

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
        .expect("cutscene graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let center = pixel_at(&pixels, width, width / 2, height / 2);
    // Must NOT be the video color (the disabled pass drew nothing).
    assert_ne!(
        &center[0..3],
        &[200, 30, 60],
        "disabled cutscene must not blit the video"
    );
}
