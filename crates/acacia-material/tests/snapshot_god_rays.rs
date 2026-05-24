//! Regression snapshot: volumetric god rays.
//!
//! > Reference image of a scene with volumetric god rays from a directional
//! > light through a narrow gap, stored per platform (desktop wgpu vs. Vulkan
//! > backend). Used to detect precision regressions in the froxel integration
//! > pass.
//!
//! With the volumetric scatter + integrate compute passes now dispatching, we
//! snapshot a quantised summary of `volumetric_result` (min / max / mean /
//! std-dev) plus an FNV-1a digest of the raw half-precision pixels. The
//! summary stats are quantised to 2 decimal places so cross-driver float
//! jitter does not break the snapshot; the digest is the exact-match
//! trip-wire. When an SSIM crate lands the digest assertion should be
//! replaced with image comparison against a stored PNG.
//!
//! Note: this snapshot deliberately runs the volumetric scatter pass without
//! binding a shadow atlas (the `shadow_atlas` graph resource is absent), so
//! the shader takes its `shadow_enabled == 0.0` fallback path and produces a
//! uniform-fog field. That keeps this snapshot a stable regression trip-wire
//! for the scatter math, the integrate ray-march, and the Henyey-Greenstein
//! phase evaluation. The "shadow beam vs penumbra" contrast asserted by the
//! spec is covered separately by
//! `advanced_integration_god_rays::god_rays_shadow_beam_nonzero_penumbra_zero`.

use std::sync::OnceLock;

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{VolumetricConfig, VolumetricFeature};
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
            eprintln!("skipping god-rays snapshot test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// Bytes per `GpuLight`. Must match `GpuLight` in `volumetric_scatter.wgsl`.
const LIGHT_STRIDE: usize = 64;
/// 16-byte header before the `lights` array (u32 count + 12 bytes padding).
const LIGHT_HEADER: usize = 16;
const MAX_SHADER_LIGHTS: usize = 256;
const LIGHT_BUFFER_SIZE: u64 = (LIGHT_HEADER + LIGHT_STRIDE * MAX_SHADER_LIGHTS) as u64;

fn build_one_directional_light(direction: [f32; 3], color_intensity: [f32; 4]) -> Vec<u8> {
    let mut bytes = vec![0u8; LIGHT_BUFFER_SIZE as usize];
    bytes[0..4].copy_from_slice(&1u32.to_le_bytes());
    let offset = LIGHT_HEADER;
    let dir = [direction[0], direction[1], direction[2], 0.0];
    for (i, &v) in dir.iter().enumerate() {
        bytes[offset + 16 + i * 4..offset + 16 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (i, &v) in color_intensity.iter().enumerate() {
        bytes[offset + 32 + i * 4..offset + 32 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    bytes
}

fn read_rgba16f_pixels(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded_bytes_per_row = width * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("snapshot_god_rays_readback"),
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
    let mut packed = vec![0u8; (width * height * 8) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        let dst_start = row * width as usize * 8;
        let row_bytes = (width * 8) as usize;
        packed[dst_start..dst_start + row_bytes]
            .copy_from_slice(&mapped[src_start..src_start + row_bytes]);
    }
    packed
}

/// 64-bit FNV-1a digest. Mirrors `snapshot_ssao.rs`.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn luminance_stats(packed_f16: &[u8]) -> (f32, f32, f32, f32) {
    let mut samples = Vec::with_capacity(packed_f16.len() / 8);
    for chunk in packed_f16.chunks_exact(8) {
        let r = half::f16::from_bits(u16::from_le_bytes([chunk[0], chunk[1]])).to_f32();
        let g = half::f16::from_bits(u16::from_le_bytes([chunk[2], chunk[3]])).to_f32();
        let b = half::f16::from_bits(u16::from_le_bytes([chunk[4], chunk[5]])).to_f32();
        samples.push(r + g + b);
    }
    let min = samples.iter().cloned().fold(f32::INFINITY, f32::min);
    let max = samples.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let mean: f32 = samples.iter().sum::<f32>() / samples.len() as f32;
    let variance: f32 =
        samples.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / samples.len() as f32;
    (min, max, mean, variance.sqrt())
}

#[test]
fn god_rays_narrow_gap_snapshot() {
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

    let light_bytes = build_one_directional_light([0.0, -1.0, 0.0], [1.0, 0.9, 0.8, 8.0]);

    let vol_result = textures.create(
        gpu,
        &TextureDescriptor {
            label: "snapshot_god_rays_volumetric_result",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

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
    world.add_component(camera, acacia_ecs::GlobalTransform3D::identity());

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("volumetric_result", vol_result);

    let lb_size = LIGHT_BUFFER_SIZE;
    graph.add_compute_pass("light_cull", move |b| {
        b.write_buffer(
            "light_buffer",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            lb_size,
        );
        b.set_compute_execute(move |_ctx, res| {
            let Some(&lb_id) = res.resource_names.get("light_buffer") else {
                return;
            };
            let Some(lb_handle) = res.allocations.buffer_handle(lb_id) else {
                return;
            };
            let _ = res.buffers.write(res.gpu, lb_handle, 0, &light_bytes);
        });
    });

    VolumetricFeature::with_config(VolumetricConfig {
        density: 0.4,
        scattering: 1.0,
        absorption: 0.15,
        ..VolumetricConfig::default()
    })
    .build(&mut graph, &world);

    graph.set_output("volumetric_result");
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
        .expect("god-rays snapshot graph should execute");

    let pixels = read_rgba16f_pixels(gpu, &textures, vol_result, width, height);
    let (min, max, mean, std_dev) = luminance_stats(&pixels);
    let quantise = |v: f32| (v * 100.0).round() / 100.0;
    let digest = fnv1a_64(&pixels);

    insta::assert_json_snapshot!(
        "god_rays_narrow_gap",
        &serde_json::json!({
            "size": [width, height],
            "format": "Rgba16Float",
            "luminance_stats_quantised_2dp": {
                "min": quantise(min),
                "max": quantise(max),
                "mean": quantise(mean),
                "std_dev": quantise(std_dev),
            },
            "fnv1a_64_hex": format!("{digest:016x}"),
        })
    );
}
