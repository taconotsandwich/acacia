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

fn screen_camera_rect_pixels_at(
    depth_test: bool,
    width: u32,
    height: u32,
    layout_size: [f32; 2],
    screen_rect: Option<[i32; 4]>,
    outside_xy: (u32, u32),
    inside_xy: (u32, u32),
) -> Option<([u8; 4], [u8; 4])> {
    let _guard = gpu_test_lock();
    let gpu = try_init_gpu()?;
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
        "ui_screen_camera_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(gpu, &mut textures, "ui_screen_camera_depth", width, height);
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    let view_index = if screen_rect.is_some() { 1 } else { 0 };
    let view_count = view_index + 1;
    gpu_buffers.ensure_buffers(gpu.device(), view_count, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);
    if view_index != 0 {
        gpu_buffers.upload_orthographic_view_matrix_at(
            gpu.queue(),
            view_index,
            layout_size[0],
            layout_size[1],
        );
    }

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [20.0, 20.0],
        size: [20.0, 20.0],
        color: [0.0, 1.0, 0.0, 1.0],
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

    let mut camera_list = UiScreenCameraDrawList::new();
    let camera_entity = Entity::new(0, 2);
    camera_list.entries.push(UiCanvasDrawEntry {
        entity: Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: Some(camera_entity),
        world_placement: None,
        view_index: view_index as u32,
        layout_size,
        screen_rect,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    let mut world = World::new();
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera_entity),
        is_main: true,
        target_texture: None,
    });
    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(camera_list);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    graph.import_texture("depth", depth);
    graph.add_pass("clear_depth", |b| {
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    UiScreenCameraFeature.build(&mut graph, &world);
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
        .expect("screen-camera UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let outside = pixel_at(&pixels, width, outside_xy.0, outside_xy.1);
    let inside = pixel_at(&pixels, width, inside_xy.0, inside_xy.1);

    Some((outside, inside))
}

fn screen_camera_rect_pixels(depth_test: bool) -> Option<([u8; 4], [u8; 4])> {
    screen_camera_rect_pixels_at(depth_test, 64, 64, [64.0, 64.0], None, (8, 8), (28, 28))
}

#[test]
fn gpu_ui_screen_camera_rect_paints_current_camera_pixels() {
    let Some((outside, inside)) = screen_camera_rect_pixels(true) else {
        return;
    };

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green screen-camera UI pixel, got {inside:?}"
    );
}

#[test]
fn gpu_ui_screen_camera_rect_without_depth_test_uses_depth_compatible_pipeline() {
    let Some((outside, inside)) = screen_camera_rect_pixels(false) else {
        return;
    };

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green screen-camera UI pixel, got {inside:?}"
    );
}

#[test]
fn gpu_ui_screen_camera_rect_respects_entry_screen_rect() {
    let Some((outside, inside)) = screen_camera_rect_pixels_at(
        true,
        128,
        64,
        [64.0, 64.0],
        Some([32, 0, 64, 64]),
        (28, 28),
        (60, 28),
    ) else {
        return;
    };

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green constrained screen-camera UI pixel, got {inside:?}"
    );
}

fn targeted_screen_camera_pixel(
    authoring_preview: bool,
    insert_current_camera: bool,
) -> Option<[u8; 4]> {
    let _guard = gpu_test_lock();
    let gpu = try_init_gpu()?;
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
        "ui_targeted_screen_camera_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(
        gpu,
        &mut textures,
        "ui_targeted_screen_camera_depth",
        width,
        height,
    );
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    let screen_rect = authoring_preview.then_some([0, 0, width as i32, height as i32]);
    let view_index = if screen_rect.is_some() { 1 } else { 0 };
    gpu_buffers.ensure_buffers(gpu.device(), view_index + 1, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);
    if view_index != 0 {
        gpu_buffers.upload_orthographic_view_matrix_at(
            gpu.queue(),
            view_index,
            width as f32,
            height as f32,
        );
    }

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [20.0, 20.0],
        size: [20.0, 20.0],
        color: [0.0, 1.0, 0.0, 1.0],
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

    let mut world = World::new();
    let editor_camera = world.spawn();
    let authored_camera = world.spawn();
    let mut camera_list = UiScreenCameraDrawList::new();
    camera_list.entries.push(UiCanvasDrawEntry {
        entity: Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: Some(authored_camera),
        world_placement: None,
        view_index: view_index as u32,
        layout_size: [width as f32, height as f32],
        screen_rect,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: true,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    if insert_current_camera {
        world.insert_resource(CurrentRenderCamera {
            entity: Some(editor_camera),
            is_main: true,
            target_texture: None,
        });
    }
    if authoring_preview {
        let mut preview = UiScreenCameraAuthoringPreview::default();
        preview.set_main_target(
            authored_camera,
            [0, 0, width as i32, height as i32],
            [width, height],
            1.0,
        );
        world.insert_resource(preview);
    }
    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(camera_list);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    graph.import_texture("depth", depth);
    graph.add_pass("clear_depth", |b| {
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    UiScreenCameraFeature.build(&mut graph, &world);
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
        .expect("targeted screen-camera UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    Some(pixel_at(&pixels, width, 28, 28))
}

#[test]
fn gpu_ui_screen_camera_targeted_entry_is_filtered_without_authoring_preview() {
    let Some(inside) = targeted_screen_camera_pixel(false, true) else {
        return;
    };

    assert_eq!(inside, [0, 0, 0, 255]);
}

#[test]
fn gpu_ui_screen_camera_authoring_preview_paints_targeted_entry() {
    let Some(inside) = targeted_screen_camera_pixel(true, true) else {
        return;
    };

    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green targeted screen-camera UI pixel, got {inside:?}"
    );
}

#[test]
fn gpu_ui_screen_camera_authoring_preview_paints_without_current_3d_camera() {
    let Some(inside) = targeted_screen_camera_pixel(true, false) else {
        return;
    };

    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green 2D authoring screen-camera UI pixel, got {inside:?}"
    );
}

#[test]
fn gpu_ui_world_space_rect_uses_canvas_transform() {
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
        "ui_world_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(gpu, &mut textures, "ui_world_depth", width, height);
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    gpu_buffers.ensure_buffers(gpu.device(), 2, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [16.0, 16.0],
        size: [32.0, 32.0],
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

    let mut world_list = UiWorldSpaceDrawList::new();
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera_entity = world.spawn();
    let canvas_entity = world.spawn();
    world_list.entries.push(UiCanvasDrawEntry {
        entity: canvas_entity,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: Some(canvas_entity),
        view_index: 1,
        layout_size: [64.0, 64.0],
        screen_rect: None,
        pixels_per_unit: 32.0,
        world_size: [2.0, 2.0],
        depth_test: true,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    let camera = Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    };
    world.add_component(camera_entity, camera.clone());
    // The camera looks along +Z; rotate 180 deg about up to reproduce the old
    // -Z-facing view so the world-space canvas (at -Z) projects to the same pixels.
    let camera_transform = GlobalTransform3D {
        rotation: glam::Quat::from_rotation_y(std::f32::consts::PI),
        ..GlobalTransform3D::identity()
    };
    world.add_component(camera_entity, camera_transform);
    world.add_component(
        canvas_entity,
        GlobalTransform3D {
            position: glam::Vec3::new(0.0, 0.0, -2.0),
            ..GlobalTransform3D::identity()
        },
    );
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera_entity),
        is_main: true,
        target_texture: None,
    });
    world.insert_resource(CurrentRenderView::from_camera3d(
        camera_entity,
        &camera,
        &camera_transform,
    ));
    world.insert_resource(ScreenSize { width, height });
    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(world_list);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    graph.import_texture("depth", depth);
    graph.add_pass("clear_depth", |b| {
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    UiWorldSpaceFeature.build(&mut graph, &world);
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
        .expect("world-space UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let center = pixel_at(&pixels, width, 32, 32);
    let outside = pixel_at(&pixels, width, 4, 4);

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        center[0] > 200 && center[1] < 40 && center[2] < 40 && center[3] == 255,
        "expected red world-space UI pixel, got {center:?}"
    );
}

#[test]
fn gpu_ui_world_space_rect_uses_canvas_transform_2d_without_3d_camera() {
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
        "ui_world_2d_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(gpu, &mut textures, "ui_world_2d_depth", width, height);
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    gpu_buffers.ensure_buffers(gpu.device(), 2, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [16.0, 16.0],
        size: [32.0, 32.0],
        color: [0.0, 0.0, 1.0, 1.0],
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

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");

    let camera_entity = world.spawn();
    let camera = Camera2D::default();
    let camera_transform = GlobalTransform2D::identity();
    let screen = ScreenSize { width, height };
    let ppu = PixelsPerUnit(32.0);
    world.add_component(camera_entity, camera);
    world.add_component(camera_entity, camera_transform);
    world.insert_resource(screen);
    world.insert_resource(ppu);
    world.insert_resource(CurrentRenderView {
        entity: Some(camera_entity),
        space: RenderViewSpace::World2D,
        view_projection: build_view_projection(&camera, camera_transform.position, &screen, &ppu),
        camera_rotation: glam::Quat::IDENTITY,
        target_texture: None,
    });

    let canvas_entity = world.spawn();
    world.add_component(canvas_entity, GlobalTransform2D::identity());

    let mut world_list = UiWorldSpaceDrawList::new();
    world_list.entries.push(UiCanvasDrawEntry {
        entity: canvas_entity,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: Some(canvas_entity),
        view_index: 1,
        layout_size: [64.0, 64.0],
        screen_rect: None,
        pixels_per_unit: 32.0,
        world_size: [2.0, 2.0],
        depth_test: true,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(world_list);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    graph.import_texture("depth", depth);
    graph.add_pass("clear_depth", |b| {
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    UiWorldSpaceFeature.build(&mut graph, &world);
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
        .expect("2D world-space UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let center = pixel_at(&pixels, width, 32, 32);
    let outside = pixel_at(&pixels, width, 4, 4);

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        center[2] > 200 && center[0] < 40 && center[1] < 40 && center[3] == 255,
        "expected blue 2D world-space UI pixel, got {center:?}"
    );
}
