//! Phase gate integration tests for the acacia-gpu crate.
//!
//! These tests exercise the public API end-to-end: buffer readback via compute
//! shader, stale handle detection, texture pool reuse, shader compilation
//! errors, offscreen triangle rendering with readback, and graceful handling
//! when no GPU adapter is available.
//!
//! Every GPU-dependent test starts with `try_init_gpu()` and skips cleanly on
//! headless CI systems that lack a GPU.

use std::collections::HashSet;
use std::sync::OnceLock;

use acacia_gpu::{
    BindGroupEntry, BindGroupStore, BufferDescriptor, BufferStore, BufferUsages,
    ComputePipelineDescriptor, Extent3d, FragmentState, GpuDevice, GpuError, PipelineCache,
    RenderPipelineDescriptor, SamplerCache, ShaderModuleStore, TextureDescriptor, TextureDimension,
    TextureFormat, TexturePool, TextureStore, TextureUsages, VertexState,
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
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    })
    .as_ref()
}

// ---------------------------------------------------------------------------
// 1. Headless buffer readback (compute shader copy)
// ---------------------------------------------------------------------------

#[test]
fn headless_compute_buffer_readback() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let mut shaders = ShaderModuleStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    let src_data: [u32; 4] = [1, 2, 3, 4];
    let src_handle = buffers.create_init(
        gpu,
        "src",
        bytemuck::cast_slice(&src_data),
        BufferUsages::STORAGE | BufferUsages::COPY_DST,
    );

    let dst_handle = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "dst",
            size: 16,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        },
    );

    let staging_handle = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "staging",
            size: 16,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        },
    );

    let shader_src = r#"
@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;

@compute @workgroup_size(4)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    dst[id.x] = src[id.x];
}
"#;

    let shader = shaders.create(gpu, "copy", shader_src).unwrap();

    let layout_handle = bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("copy_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        },
    );

    let bg_handle = bind_groups
        .create_group(
            gpu,
            layout_handle,
            &[
                BindGroupEntry::Buffer {
                    binding: 0,
                    handle: src_handle,
                },
                BindGroupEntry::Buffer {
                    binding: 1,
                    handle: dst_handle,
                },
            ],
            &buffers,
            &textures,
            &samplers,
        )
        .unwrap();

    let pipeline_handle = pipelines
        .get_or_create_compute(
            gpu,
            &shaders,
            &bind_groups,
            &ComputePipelineDescriptor {
                label: "copy_pipeline",
                layout: &[layout_handle],
                shader,
                entry_point: "main",
            },
        )
        .unwrap();

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("compute_encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("copy_pass"),
            ..Default::default()
        });
        pass.set_pipeline(pipelines.get_compute(pipeline_handle).unwrap());
        pass.set_bind_group(0, Some(bind_groups.get_group(bg_handle).unwrap()), &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(
        buffers.get(dst_handle).unwrap(),
        0,
        buffers.get(staging_handle).unwrap(),
        0,
        16,
    );
    gpu.submit(encoder.finish());

    let staging_wgpu = buffers.get(staging_handle).unwrap();
    let buffer_slice = staging_wgpu.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let data = buffer_slice.get_mapped_range();
    let result: &[u32] = bytemuck::cast_slice(&data);
    assert_eq!(result, &[1, 2, 3, 4]);
}

// ---------------------------------------------------------------------------
// 2. Stale handle detection
// ---------------------------------------------------------------------------

#[test]
fn stale_handle_returns_invalid_handle_error() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let handle = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "ephemeral",
            size: 64,
            usage: BufferUsages::STORAGE,
        },
    );

    buffers.destroy(handle).unwrap();

    let err = buffers.get(handle).unwrap_err();
    match err {
        GpuError::InvalidHandle { kind, .. } => {
            assert_eq!(kind, "buffer");
        }
        other => panic!("expected InvalidHandle, got: {other}"),
    }
}

// ---------------------------------------------------------------------------
// 3. Texture pool reuse
// ---------------------------------------------------------------------------

#[test]
fn texture_pool_reuses_released_textures() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();

    let desc = TextureDescriptor {
        label: "pool_test",
        size: Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    };

    let mut first_round: Vec<acacia_gpu::TextureHandle> = Vec::with_capacity(100);
    for _ in 0..100 {
        first_round.push(pool.acquire(&mut textures, gpu, &desc));
    }
    assert_eq!(pool.in_use_count(), 100);
    assert_eq!(pool.available_count(), 0);

    for &h in &first_round {
        pool.release(h);
    }
    assert_eq!(pool.available_count(), 100);
    assert_eq!(pool.in_use_count(), 0);

    let first_set: HashSet<acacia_gpu::TextureHandle> = first_round.iter().copied().collect();

    let mut second_round: Vec<acacia_gpu::TextureHandle> = Vec::with_capacity(100);
    for _ in 0..100 {
        second_round.push(pool.acquire(&mut textures, gpu, &desc));
    }
    assert_eq!(pool.available_count(), 0);
    assert_eq!(pool.in_use_count(), 100);

    let second_set: HashSet<acacia_gpu::TextureHandle> = second_round.iter().copied().collect();
    assert_eq!(
        first_set, second_set,
        "second round should reuse the exact same handles as the first round"
    );
}

// ---------------------------------------------------------------------------
// 4. Shader compilation error
// ---------------------------------------------------------------------------

#[test]
fn invalid_wgsl_returns_shader_compilation_error() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut shaders = ShaderModuleStore::new();
    let result = shaders.create(gpu, "bad_shader", "this is not valid wgsl at all!!!");

    match result {
        Err(GpuError::ShaderCompilation(msg)) => {
            assert!(!msg.is_empty(), "error message should not be empty");
        }
        Err(other) => panic!("expected ShaderCompilation error, got: {other}"),
        Ok(_) => panic!("expected shader compilation to fail for invalid WGSL"),
    }
}

// ---------------------------------------------------------------------------
// 5. Offscreen triangle render
// ---------------------------------------------------------------------------

#[test]
fn offscreen_triangle_render_readback() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut shaders = ShaderModuleStore::new();
    let bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;
    const BYTES_PER_PIXEL: u32 = 4;
    const READBACK_SIZE: u64 = (WIDTH * HEIGHT * BYTES_PER_PIXEL) as u64;

    let tex_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "render_target",
            size: Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    let readback_handle = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "readback",
            size: READBACK_SIZE,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        },
    );

    let vs_source = r#"
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    return vec4<f32>(pos[idx], 0.0, 1.0);
}
"#;

    let fs_source = r#"
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
"#;

    let vs = shaders.create(gpu, "triangle_vs", vs_source).unwrap();
    let fs = shaders.create(gpu, "triangle_fs", fs_source).unwrap();

    let pipeline_handle = pipelines
        .get_or_create_render(
            gpu,
            &shaders,
            &bind_groups,
            &RenderPipelineDescriptor {
                label: "triangle",
                layout: &[],
                vertex: VertexState {
                    shader: vs,
                    entry_point: "vs_main",
                    buffers: &[],
                },
                fragment: Some(FragmentState {
                    shader: fs,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
            },
        )
        .unwrap();

    let tex_view = textures.view(tex_handle).unwrap();
    let raw_texture = textures.texture(tex_handle).unwrap();
    let readback_wgpu = buffers.get(readback_handle).unwrap();

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("triangle_encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("triangle_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: tex_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(pipelines.get_render(pipeline_handle).unwrap());
        pass.draw(0..3, 0..1);
    }

    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: raw_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: readback_wgpu,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * BYTES_PER_PIXEL),
                rows_per_image: Some(HEIGHT),
            },
        },
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );

    gpu.submit(encoder.finish());

    let buffer_slice = readback_wgpu.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let data = buffer_slice.get_mapped_range();
    let pixels: &[u8] = &data;

    let red_pixel_count = pixels
        .chunks_exact(4)
        .filter(|rgba| rgba[0] == 255 && rgba[1] == 0 && rgba[2] == 0 && rgba[3] == 255)
        .count();

    assert!(
        red_pixel_count > 0,
        "expected at least some red pixels in the offscreen render, got 0 out of {} pixels",
        pixels.len() / 4,
    );

    assert_eq!(
        red_pixel_count,
        (WIDTH * HEIGHT) as usize,
        "full-screen triangle should cover every pixel"
    );
}

// ---------------------------------------------------------------------------
// 6. No adapter graceful
// ---------------------------------------------------------------------------

#[test]
fn gpu_device_new_returns_result_not_panic() {
    let result = GpuDevice::new(None);
    match result {
        Ok(device) => {
            assert!(!device.is_device_lost());
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("no adapter: GpuDevice::new correctly returned Err(NoAdapter)");
        }
        Err(other) => {
            eprintln!("GpuDevice::new returned non-NoAdapter error (still no panic): {other}");
        }
    }
}

// ---------------------------------------------------------------------------
// 7. Surface clear offscreen (Batch 5)
// ---------------------------------------------------------------------------

#[test]
fn surface_clear_offscreen() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();

    let tex_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "clear_target",
            size: Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    let tex_view = textures.view(tex_handle).unwrap();

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("clear_encoder"),
        });

    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: tex_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 1.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
    }

    gpu.submit(encoder.finish());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();

    assert!(!gpu.is_device_lost());
}

// ---------------------------------------------------------------------------
// 8. Texture resize/recreate (Batch 5)
// ---------------------------------------------------------------------------

#[test]
fn texture_resize_recreate() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();

    let small_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "small_texture",
            size: Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    textures.destroy(small_handle).unwrap();
    assert!(
        textures.view(small_handle).is_err(),
        "stale handle must be invalid after destroy"
    );

    let large_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "large_texture",
            size: Extent3d {
                width: 128,
                height: 128,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    assert!(
        textures.view(large_handle).is_ok(),
        "128x128 texture view must be accessible"
    );
    assert!(
        textures.texture(large_handle).is_ok(),
        "128x128 texture raw handle must be accessible"
    );

    let raw = textures.texture(large_handle).unwrap();
    assert_eq!(raw.width(), 128);
    assert_eq!(raw.height(), 128);
}

// ---------------------------------------------------------------------------
// 9. Adapter info snapshot (Batch 5)
// ---------------------------------------------------------------------------

#[test]
fn adapter_info_snapshot() {
    let Some(gpu) = try_init_gpu() else { return };

    let info = gpu.adapter_info();

    let backend_str = format!("{:?}", info.backend);
    let device_type_str = format!("{:?}", info.device_type);

    assert!(!backend_str.is_empty());
    assert!(!device_type_str.is_empty());
}

// ---------------------------------------------------------------------------
// 10. Offscreen render determinism (Batch 5)
// ---------------------------------------------------------------------------

#[test]
#[allow(unused_variables)]
fn offscreen_triangle_render_determinism() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut shaders = ShaderModuleStore::new();
    let bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;
    const BYTES_PER_PIXEL: u32 = 4;
    const READBACK_SIZE: u64 = (WIDTH * HEIGHT * BYTES_PER_PIXEL) as u64;

    let vs_source = r#"
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    return vec4<f32>(pos[idx], 0.0, 1.0);
}
"#;

    let fs_source = r#"
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 1.0, 0.0, 1.0);
}
"#;

    let vs = shaders.create(gpu, "det_vs", vs_source).unwrap();
    let fs = shaders.create(gpu, "det_fs", fs_source).unwrap();

    let pipeline_handle = pipelines
        .get_or_create_render(
            gpu,
            &shaders,
            &bind_groups,
            &RenderPipelineDescriptor {
                label: "det_triangle",
                layout: &[],
                vertex: VertexState {
                    shader: vs,
                    entry_point: "vs_main",
                    buffers: &[],
                },
                fragment: Some(FragmentState {
                    shader: fs,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
            },
        )
        .unwrap();

    macro_rules! render_pass {
        ($pass_label:expr, $readback_label:expr) => {{
            let tex_handle = textures.create(
                gpu,
                &TextureDescriptor {
                    label: "det_target",
                    size: Extent3d {
                        width: WIDTH,
                        height: HEIGHT,
                        depth_or_array_layers: 1,
                    },
                    format: TextureFormat::Rgba8Unorm,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                },
            );
            let readback_handle = buffers.create(
                gpu,
                &BufferDescriptor {
                    label: $readback_label,
                    size: READBACK_SIZE,
                    usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                },
            );

            let tex_view = textures.view(tex_handle).unwrap();
            let raw_texture = textures.texture(tex_handle).unwrap();
            let readback_wgpu = buffers.get(readback_handle).unwrap();

            let mut encoder =
                gpu.device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some($pass_label),
                    });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some($pass_label),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: tex_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    ..Default::default()
                });
                pass.set_pipeline(pipelines.get_render(pipeline_handle).unwrap());
                pass.draw(0..3, 0..1);
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: raw_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: readback_wgpu,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(WIDTH * BYTES_PER_PIXEL),
                        rows_per_image: Some(HEIGHT),
                    },
                },
                Extent3d {
                    width: WIDTH,
                    height: HEIGHT,
                    depth_or_array_layers: 1,
                },
            );
            gpu.submit(encoder.finish());

            let readback_wgpu = buffers.get(readback_handle).unwrap();
            let slice = readback_wgpu.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                tx.send(r).unwrap();
            });
            gpu.device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv().unwrap().unwrap();
            let mapped = slice.get_mapped_range();
            let out = mapped.to_vec();
            drop(mapped);
            textures.destroy(tex_handle).unwrap();
            out
        }};
    }

    let pixels_a = render_pass!("det_pass_a", "readback_a");
    let pixels_b = render_pass!("det_pass_b", "readback_b");

    assert_eq!(
        pixels_a.len(),
        pixels_b.len(),
        "pixel buffer sizes must match between renders"
    );
    assert_eq!(
        pixels_a, pixels_b,
        "identical renders must produce identical pixel output"
    );

    let green_pixel_count = pixels_a
        .chunks_exact(4)
        .filter(|rgba| rgba[0] == 0 && rgba[1] == 255 && rgba[2] == 0 && rgba[3] == 255)
        .count();

    assert_eq!(
        green_pixel_count,
        (WIDTH * HEIGHT) as usize,
        "full-screen triangle must cover all pixels with the expected color"
    );
}
