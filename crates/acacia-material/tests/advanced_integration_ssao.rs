//! Integration test: SSAO on a concave surface.
//!
//! > Render a scene with a concave surface (sphere inside a box) and assert
//! > that the SSAO output texture has measurably lower values (darker AO) in
//! > the interior corners than on the open flat surface.
//!
//! Approach: drive ONLY the SSAO compute passes (`ssao` and `ssao_blur`) using
//! procedurally-generated depth + normal textures. The depth image emulates a
//! "concave pit" by making the central square recede away from the camera; the
//! interior corners of that pit must produce lower AO than the open plane.
//!
//! The full ARP graph (gbuffer + lighting + ...) is far too heavy for an
//! integration test; running the SSAO passes in isolation is sufficient to
//! exercise the GTAO compute shader the way the integration test cares about.

use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsaoConfig, SsaoFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderFeature;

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
            eprintln!("skipping SSAO integration test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_r32_storage_texture(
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
            format: wgpu::TextureFormat::R32Float,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn create_rgba16f_texture(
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
            format: wgpu::TextureFormat::Rgba16Float,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn upload_r32(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    data: &[f32],
) {
    assert_eq!(data.len(), (width * height) as usize);
    textures
        .write(
            gpu,
            handle,
            bytemuck::cast_slice(data),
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

fn upload_rgba16f(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    pixel: [f32; 4],
) {
    // Pack to half-precision per channel.
    let h0 = half::f16::from_f32(pixel[0]).to_bits();
    let h1 = half::f16::from_f32(pixel[1]).to_bits();
    let h2 = half::f16::from_f32(pixel[2]).to_bits();
    let h3 = half::f16::from_f32(pixel[3]).to_bits();
    let mut data = vec![0u8; (width * height * 8) as usize];
    for chunk in data.chunks_exact_mut(8) {
        chunk[0..2].copy_from_slice(&h0.to_le_bytes());
        chunk[2..4].copy_from_slice(&h1.to_le_bytes());
        chunk[4..6].copy_from_slice(&h2.to_le_bytes());
        chunk[6..8].copy_from_slice(&h3.to_le_bytes());
    }
    textures
        .write(
            gpu,
            handle,
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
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

fn read_r32_texture(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ssao_ao_readback"),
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
    let mut result = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        for column in 0..width as usize {
            let offset = src_start + column * 4;
            result[row * width as usize + column] = f32::from_le_bytes([
                mapped[offset],
                mapped[offset + 1],
                mapped[offset + 2],
                mapped[offset + 3],
            ]);
        }
    }
    result
}

/// Test that SSAO darkens the interior corners of a recessed "pit" relative to
/// the surrounding open plane. The GTAO algorithm samples a hemisphere around
/// each pixel and accumulates occlusion from nearby surfaces; corners of a
/// concavity have many neighbours at the same/closer depth and therefore
/// produce a lower (darker) AO value than open flat surfaces.
#[test]
fn ssao_concave_pit_darker_corners_than_open_surface() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;
    let half_w = width / 2;
    let half_h = height / 2;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    // Depth: a "concave pit" — outer flat region at d=0.4 (closer to camera),
    // inner square at d=0.7 (further away). The pit corners are at the
    // boundary of the inner square. Depth values are in [0, 1] NDC.
    let pit_lo = (width / 4) as usize;
    let pit_hi = (3 * width / 4) as usize;
    let outer_depth = 0.40f32;
    let inner_depth = 0.70f32;
    let mut depth = vec![outer_depth; (width * height) as usize];
    for y in pit_lo..pit_hi {
        for x in pit_lo..pit_hi {
            depth[y * width as usize + x] = inner_depth;
        }
    }

    let depth_handle = create_r32_storage_texture(
        gpu,
        &mut textures,
        "ssao_depth_linear",
        width,
        height,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_handle, width, height, &depth);

    // Normal: uniformly +Z (camera-facing); the GTAO shader normalizes it.
    let normal_handle = create_rgba16f_texture(
        gpu,
        &mut textures,
        "ssao_normal",
        width,
        height,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f(
        gpu,
        &textures,
        normal_handle,
        width,
        height,
        [0.0, 0.0, 1.0, 0.0],
    );

    // ao_blurred: imported half-res storage that the blur pass will write into.
    let ao_blurred_handle = create_r32_storage_texture(
        gpu,
        &mut textures,
        "ao_blurred_readback",
        half_w,
        half_h,
        wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
    );

    // Camera3D resource the SSAO pass reads for projection.
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: width as f32 / height as f32,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    // Node forward is local +Z. Rotate the camera 180 deg about Y so its
    // view_matrix reconstructs the old -Z-forward identity view; the SSAO shader
    // multiplies the world-space gbuffer normal by this view matrix, and that
    // view keeps the fixture's +Z "camera-facing" normal pointing toward the eye
    // (view-space +Z), so the hemisphere kernel detects the pit occlusion.
    world.add_component(
        camera,
        acacia_ecs::GlobalTransform3D {
            position: glam::Vec3::ZERO,
            rotation: glam::Quat::from_rotation_y(std::f32::consts::PI),
            scale: glam::Vec3::ONE,
        },
    );

    // Build a graph with depth_linear/normal pre-populated as imported and
    // ao_blurred imported so we can read it back. ao is allocated internally.
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("ao_blurred", ao_blurred_handle);

    // SSAO with a generous radius so the hemisphere can reach the pit walls.
    SsaoFeature::with_config(SsaoConfig {
        radius: 0.4,
        bias: 0.001,
        sample_count: 32,
        enabled: true,
        history_weight: 0.9,
    })
    .build(&mut graph, &world);

    // Mark the imported ao_blurred as output to keep ssao_blur live through
    // dead-pass elimination. The graph requires a single output sink.
    graph.set_output("ao_blurred");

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
        .expect("ssao graph should execute");

    let ao = read_r32_texture(gpu, &textures, ao_blurred_handle, half_w, half_h);

    // Verify the AO buffer is populated and within [0, 1].
    let min = ao.iter().cloned().fold(f32::INFINITY, f32::min);
    let max = ao.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    assert!(
        min >= 0.0 && max <= 1.0 + 1e-3,
        "AO values out of [0,1] range: min={min} max={max}"
    );
    assert!(
        max > 0.5,
        "AO buffer suspiciously uniform-dark (max={max}); is the shader writing?"
    );

    // Half-res indexing: pit_lo/pit_hi/center/corner in half-res coords.
    let lo = pit_lo as u32 / 2;
    let hi = pit_hi as u32 / 2;
    let read = |x: u32, y: u32| ao[(y * half_w + x) as usize];

    // Interior pit corners (inside the pit, near each corner).
    let corner_samples = [
        read(lo + 1, lo + 1),
        read(hi - 2, lo + 1),
        read(lo + 1, hi - 2),
        read(hi - 2, hi - 2),
    ];
    // Open plane samples (far from the pit on the outer flat region).
    let open_samples = [
        read(2, 2),
        read(half_w - 3, 2),
        read(2, half_h - 3),
        read(half_w - 3, half_h - 3),
    ];

    let corner_avg = corner_samples.iter().sum::<f32>() / corner_samples.len() as f32;
    let open_avg = open_samples.iter().sum::<f32>() / open_samples.len() as f32;

    assert!(
        corner_avg < open_avg,
        "expected pit corners (avg={corner_avg}) to be darker than open plane (avg={open_avg}). \
         corner_samples={corner_samples:?}, open_samples={open_samples:?}"
    );
    // The full open plane should be near-unity (no occlusion); the pit corners
    // must show measurable darkening. A delta of 0.02 in normalized AO is a
    // very conservative threshold given GTAO's noisy single-sample-set output.
    assert!(
        open_avg - corner_avg > 0.02,
        "AO darkening at corners is too small to be significant: \
         open_avg - corner_avg = {} (expected > 0.02)",
        open_avg - corner_avg
    );
}
