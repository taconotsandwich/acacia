//! Regression snapshot: SSR composite output.
//!
//! > Reference image of the SSR composite output for a planar reflector
//! > scene. Used to catch regressions in the hierarchical depth mip chain
//! > traversal.
//!
//! With the env-map fallback wired up (`shaders/post/ssr.wgsl` samples the
//! bound cubemap on miss instead of writing `vec4(0.0)`), the SSR result
//! texture for a camera-facing planar reflector is fully populated by the
//! env-map sample. This snapshot captures the digest of that buffer plus a
//! small set of summary statistics, mirroring the SSAO snapshot pattern in
//! `snapshot_ssao.rs`.
//!
//! The reflector faces the camera (normal +Z, camera looks down -Z), so every
//! reflected ray points back toward/behind the camera and projects behind the
//! near plane. The HiZ traversal in `ssr.wgsl` detects this (both projected
//! endpoints must have w > 0) and treats it as a miss, so EVERY pixel takes
//! the env-map fallback: solid green (0,1,0) at intensity 1.0 with
//! roughness_fade 1.0 -> rgb magnitude and alpha are a uniform 1.0
//! (std_dev 0). This is the ideal planar reflection for a scene with no
//! on-screen geometry to reflect. The earlier uniform-linear-march snapshot
//! had min=0 / std_dev=0.14 from spurious near-edge false hits the HiZ trace
//! no longer produces; the digest was regenerated intentionally to pin the
//! clean result.

use std::sync::OnceLock;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsrConfig, SsrFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderTargetSettings};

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
            eprintln!("skipping SSR snapshot test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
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
            format,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn write_texture_bytes(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    data: &[u8],
) {
    textures
        .write(
            gpu,
            handle,
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * bytes_per_pixel),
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

fn upload_r32(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    data: &[f32],
) {
    assert_eq!(data.len(), (width * height) as usize);
    write_texture_bytes(
        gpu,
        textures,
        handle,
        width,
        height,
        4,
        bytemuck::cast_slice(data),
    );
}

fn upload_rg8(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    rg: [u8; 2],
) {
    let mut data = vec![0u8; (width * height * 2) as usize];
    for chunk in data.chunks_exact_mut(2) {
        chunk[0] = rg[0];
        chunk[1] = rg[1];
    }
    write_texture_bytes(gpu, textures, handle, width, height, 2, &data);
}

fn upload_rgba16f_uniform(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    pixel: [f32; 4],
) {
    let halves = [
        half::f16::from_f32(pixel[0]).to_bits(),
        half::f16::from_f32(pixel[1]).to_bits(),
        half::f16::from_f32(pixel[2]).to_bits(),
        half::f16::from_f32(pixel[3]).to_bits(),
    ];
    let mut data = vec![0u8; (width * height * 8) as usize];
    for chunk in data.chunks_exact_mut(8) {
        for i in 0..4 {
            chunk[i * 2..i * 2 + 2].copy_from_slice(&halves[i].to_le_bytes());
        }
    }
    write_texture_bytes(gpu, textures, handle, width, height, 8, &data);
}

fn upload_rgba16f_normals_pointing_up(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) {
    // GBuffer normals are stored in WORLD space (see shaders/pbr/gbuffer.wgsl).
    // Under the identity camera used by this snapshot, world +Z coincides
    // with view +Z so the upload value is unchanged after the SSR
    // world->view normal transform fix.
    upload_rgba16f_uniform(gpu, textures, handle, width, height, [0.0, 0.0, 1.0, 0.0]);
}

fn read_rgba16f_texture(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<[f32; 4]> {
    let unpadded_bytes_per_row = width * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ssr_snapshot_readback"),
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
    let mut result = vec![[0f32; 4]; (width * height) as usize];
    for y in 0..height as usize {
        let src_start = y * padded_bytes_per_row as usize;
        for x in 0..width as usize {
            let offset = src_start + x * 8;
            let mut pix = [0f32; 4];
            for c in 0..4 {
                let bits = u16::from_le_bytes([mapped[offset + c * 2], mapped[offset + c * 2 + 1]]);
                pix[c] = half::f16::from_bits(bits).to_f32();
            }
            result[y * width as usize + x] = pix;
        }
    }
    result
}

/// 64-bit FNV-1a digest. Stable, deterministic, no extra deps. The same
/// trip-wire pattern is used in `snapshot_ssao.rs`; when an SSIM crate
/// lands the digest assertion should be replaced with a real image
/// comparison against a stored PNG ground truth.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Install a solid-green 1x1x6 cubemap into the world's `Skybox` resource
/// so the env-map fallback has a recognisable, deterministic colour to
/// sample. Returns the texture handle so the caller can keep it alive in
/// the `TextureStore` for the duration of the test.
fn install_green_skybox(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    world: &mut World,
) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "ssr_snapshot_envmap",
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
        },
    );
    let texture = textures.texture(handle).unwrap();
    for face in 0..6 {
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &[0u8, 255u8, 0u8, 255u8],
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
    world.insert_resource(acacia_render::skybox::Skybox {
        cubemap: handle,
        intensity: 1.0,
        enabled: true,
    });
    handle
}

/// Regression snapshot for SSR composite output on a planar-reflector
/// fixture with a known solid-green skybox. The camera-facing reflector
/// drives every pixel through the env-map fallback path so the snapshot
/// pins the cubemap-sampling code, not the on-screen ray-march.
#[test]
fn ssr_composite_planar_reflector_snapshot() {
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

    // Depth: flat camera-facing reflector plane (matches the integration
    // test fixture).
    let depth = vec![0.30f32; (width * height) as usize];
    let depth_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_depth_linear",
        width,
        height,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_handle, width, height, &depth);

    let normal_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_normal",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f_normals_pointing_up(gpu, &textures, normal_handle, width, height);

    let mr_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_metallic_roughness",
        width,
        height,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    // Mirror-smooth metallic surface so every pixel takes the SSR path.
    upload_rg8(gpu, &textures, mr_handle, width, height, [255, 0]);

    // HDR buffer pre-filled with a colour that would clash visibly with
    // green env-map fallback samples if they leaked through.
    let hdr_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_hdr",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    upload_rgba16f_uniform(
        gpu,
        &textures,
        hdr_handle,
        width,
        height,
        [0.0, 0.0, 1.0, 1.0],
    );

    let ssr_result_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_result_snapshot",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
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
    world.add_component(camera, GlobalTransform3D::identity());
    world.insert_resource(RenderTargetSettings::default());
    let _envmap_handle = install_green_skybox(gpu, &mut textures, &mut world);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("metallic_roughness", mr_handle);
    graph.import_texture("hdr", hdr_handle);
    graph.import_texture("ssr_result", ssr_result_handle);
    SsrFeature::with_config(SsrConfig {
        max_steps: 32,
        thickness: 0.5,
        max_distance: 10.0,
        enabled: true,
        history_weight: 0.85,
    })
    .build(&mut graph, &world);
    graph.set_output("hdr");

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
        .expect("ssr graph should execute");

    let pixels = read_rgba16f_texture(gpu, &textures, ssr_result_handle, width, height);

    // Coarse stats — quantised to 2 decimal places so cross-driver f32
    // jitter does not break the snapshot. Each pixel is summarised by its
    // RGB magnitude.
    let rgb_mag: Vec<f32> = pixels
        .iter()
        .map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt())
        .collect();
    let alphas: Vec<f32> = pixels.iter().map(|p| p[3]).collect();
    let stat = |v: &[f32]| -> (f32, f32, f32, f32) {
        let min = v.iter().cloned().fold(f32::INFINITY, f32::min);
        let max = v.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        let mean: f32 = v.iter().sum::<f32>() / v.len() as f32;
        let variance: f32 = v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32;
        (min, max, mean, variance.sqrt())
    };
    let quantise = |v: f32| (v * 100.0).round() / 100.0;
    let (rgb_min, rgb_max, rgb_mean, rgb_std) = stat(&rgb_mag);
    let (a_min, a_max, a_mean, a_std) = stat(&alphas);

    // Byte-level digest: exact-match trip-wire across driver, half-float
    // implementation, or shader changes. When SSIM lands this should be
    // replaced with a real image comparison.
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|p| {
            p.iter()
                .flat_map(|c| half::f16::from_f32(*c).to_bits().to_le_bytes())
                .collect::<Vec<_>>()
        })
        .collect();
    let digest = fnv1a_64(&bytes);

    insta::assert_json_snapshot!(
        "ssr_composite_planar_reflector",
        &serde_json::json!({
            "size": [width, height],
            "format": "Rgba16Float",
            "rgb_magnitude_quantised_2dp": {
                "min": quantise(rgb_min),
                "max": quantise(rgb_max),
                "mean": quantise(rgb_mean),
                "std_dev": quantise(rgb_std),
            },
            "alpha_quantised_2dp": {
                "min": quantise(a_min),
                "max": quantise(a_max),
                "mean": quantise(a_mean),
                "std_dev": quantise(a_std),
            },
            "fnv1a_64_hex": format!("{digest:016x}"),
        })
    );
}
