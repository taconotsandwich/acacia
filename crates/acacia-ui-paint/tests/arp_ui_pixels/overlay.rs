use std::sync::{Mutex, MutexGuard, OnceLock};

use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureDimension, TextureHandle, TexturePool, TextureStore, TextureUsages,
};
use acacia_render::{
    Camera3D, CurrentRenderCamera, CurrentRenderView, Projection, RenderFeature, RenderGraph,
    RenderViewSpace,
};
use acacia_render2d::{build_view_projection, Camera2D, PixelsPerUnit, ScreenSize};
use acacia_ui_paint::{
    BatchKind, UiBatch, UiCanvasDrawEntry, UiDrawList, UiGpuBuffers, UiOverlayDrawList,
    UiOverlayFeature, UiPipelineRes, UiRectInstance, UiScreenCameraAuthoringPreview,
    UiScreenCameraDrawList, UiScreenCameraFeature, UiWorldSpaceDrawList, UiWorldSpaceFeature,
};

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
            eprintln!("skipping UI pixel test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn gpu_test_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn create_depth_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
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
            format: wgpu::TextureFormat::Depth32Float,
            usage: TextureUsages::RENDER_ATTACHMENT,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    )
}

fn create_rgba8_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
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
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    )
}

fn fill_rgba8_texture(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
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
        label: Some("ui_readback_staging"),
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
fn gpu_ui_overlay_rect_paints_over_ldr_pixels() {
    let _guard = gpu_test_lock();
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

    let ldr = create_rgba8_texture(
        gpu,
        &mut textures,
        "ui_overlay_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    gpu_buffers.ensure_buffers(gpu.device(), 1, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [16.0, 16.0],
        size: [24.0, 24.0],
        color: [1.0, 0.0, 0.0, 1.0],
        corner_radii: [0.0; 4],
        border_widths: [0.0; 4],
    });
    draw_list.batches.push(UiBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        scissor: None,
        image_key: None,
    });
    gpu_buffers.upload_rect_instances(gpu.queue(), &draw_list.rect_instances);

    let mut overlay = UiOverlayDrawList::new();
    overlay.entries.push(UiCanvasDrawEntry {
        entity: Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        view_index: 0,
        layout_size: [width as f32, height as f32],
        screen_rect: None,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: true,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    let mut world = World::new();
    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(overlay);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    UiOverlayFeature.build(&mut graph, &world);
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
        .expect("UI overlay graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let outside = pixel_at(&pixels, width, 8, 8);
    let inside = pixel_at(&pixels, width, 24, 24);

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        inside[0] > 200 && inside[1] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected red UI pixel, got {inside:?}"
    );
}

