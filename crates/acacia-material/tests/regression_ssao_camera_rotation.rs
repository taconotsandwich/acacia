//! Regression: SSAO must transform GBuffer world-space normals into view
//! space before dotting them against the hemisphere kernel directions
//! (which are themselves constructed in view space). Prior to the
//! `fix(post): convert GBuffer normals to view-space in SSAO` change, the
//! shader treated `normal_tex` samples as view-space and silently produced
//! wrong occlusion under any non-identity camera rotation. The identity-
//! camera snapshot and pit integration test failed to catch this because
//! world and view space coincide there.
//!
//! Strategy: run the SSAO compute on a fixed concave-pit world (identical
//! depth + identical world-space normal `(0, 0, 1)`) with two cameras
//! sharing the same `Projection` but different `GlobalTransform3D` rotations.
//! Under the corrected shader, the view-space normal rotates with the
//! camera, so the hemisphere dot product against the (view-space) sample
//! directions yields different occlusion. Under the buggy shader the
//! sampled normal is used directly, so AO output is *identical* across
//! camera rotations - which is the failure mode this test pins.
//!
//! Concretely, the second camera is rotated 90 degrees around +Y. World
//! normal `(0, 0, 1)` then maps to a view-space normal that is roughly
//! parallel to view +X (perpendicular to the screen plane). The hemisphere
//! kernel directions live in the screen tangent plane, so `n_dot_d`
//! collapses toward 0 at most pixels and AO rises toward 1.0 (no
//! occlusion). Buggy shader keeps `n_dot_d` exactly as in the identity
//! case, so AO is unchanged.

use std::sync::OnceLock;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_post::{SsaoConfig, SsaoFeature};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderFeature;
use glam::{Quat, Vec3};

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
            eprintln!("skipping SSAO camera-rotation regression: no adapter available");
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
        label: Some("ssao_rot_readback"),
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

/// Build the concave-pit fixture used by both runs. The world-space normal
/// is uniformly `(0, 0, 1)`, which is the camera-facing direction only for
/// the identity-rotation camera. With a non-identity rotation the view-
/// space normal rotates correspondingly - that is the whole point.
fn build_pit_fixture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
) -> (TextureHandle, TextureHandle) {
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
        textures,
        "ssao_rot_depth_linear",
        width,
        height,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, textures, depth_handle, width, height, &depth);

    let normal_handle = create_rgba16f_texture(
        gpu,
        textures,
        "ssao_rot_normal",
        width,
        height,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f(
        gpu,
        textures,
        normal_handle,
        width,
        height,
        [0.0, 0.0, 1.0, 0.0],
    );

    (depth_handle, normal_handle)
}

/// Run the SSAO pipeline once with the supplied camera transform and return
/// the half-resolution AO output as a flat `Vec<f32>` in row-major order.
fn render_ssao(gpu: &GpuDevice, width: u32, height: u32, rotation: Quat) -> Vec<f32> {
    let half_w = width / 2;
    let half_h = height / 2;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let (depth_handle, normal_handle) = build_pit_fixture(gpu, &mut textures, width, height);

    let ao_blurred_handle = create_r32_storage_texture(
        gpu,
        &mut textures,
        "ssao_rot_ao_blurred",
        half_w,
        half_h,
        wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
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
    world.add_component(
        camera,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation,
            scale: Vec3::ONE,
        },
    );

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("ao_blurred", ao_blurred_handle);

    SsaoFeature::with_config(SsaoConfig {
        radius: 0.4,
        bias: 0.001,
        sample_count: 32,
        enabled: true,
        history_weight: 0.9,
    })
    .build(&mut graph, &world);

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

    read_r32_texture(gpu, &textures, ao_blurred_handle, half_w, half_h)
}

#[test]
fn ssao_uses_world_space_normals_with_camera_rotation() {
    let Some(gpu) = try_init_gpu() else { return };

    let width = 64u32;
    let height = 64u32;

    // Identity camera: view-space normal coincides with world-space normal
    // `(0, 0, 1)`, so the hemisphere kernel sees a camera-facing surface
    // and the pit's interior corners are noticeably occluded.
    let ao_identity = render_ssao(gpu, width, height, Quat::IDENTITY);

    // 90-degree +Y rotation: world normal `(0, 0, 1)` maps to view-space
    // normal roughly aligned with view +X, which is perpendicular to the
    // hemisphere kernel directions in the screen tangent plane. Under the
    // correct shader this collapses `n_dot_d` toward 0 and the AO output
    // brightens substantially. Under the buggy shader the sampled normal
    // is used as-is, so the output is byte-identical to the identity run.
    let ao_rotated = render_ssao(
        gpu,
        width,
        height,
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    );

    assert_eq!(
        ao_identity.len(),
        ao_rotated.len(),
        "AO buffers must share dimensions"
    );

    // Aggregate absolute difference: under the correct shader the two AO
    // buffers diverge measurably; under the bug they match BIT-IDENTICALLY,
    // because the only camera-derived uniforms entering the SSAO math are
    // `proj` / `inv_proj` (which depend on `Projection`, not rotation). Any
    // non-trivial mean delta therefore witnesses the world-to-view normal
    // transform being live; the 0.01 floor leaves headroom against GPU /
    // dispatch noise while comfortably catching the bug's exact-zero delta.
    let mut total_abs_diff = 0.0f32;
    for (a, b) in ao_identity.iter().zip(ao_rotated.iter()) {
        total_abs_diff += (a - b).abs();
    }
    let mean_abs_diff = total_abs_diff / ao_identity.len() as f32;

    assert!(
        mean_abs_diff > 0.01,
        "SSAO output is suspiciously identical across a 90-degree camera \
         rotation (mean abs diff = {mean_abs_diff}). A correct world-to-view \
         normal transform must propagate the rotation into the hemisphere dot \
         product; the buggy shader silently treated the world-space normal as \
         a view-space normal and produced rotation-invariant AO."
    );

    // Sanity: identity-camera AO must still show non-trivial occlusion at
    // the pit corners. Without this check, the test could pass with both
    // runs degenerating to a uniform value.
    let identity_min = ao_identity.iter().cloned().fold(f32::INFINITY, f32::min);
    let identity_max = ao_identity
        .iter()
        .cloned()
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        identity_max - identity_min > 0.05,
        "identity AO is unexpectedly uniform (min={identity_min}, \
         max={identity_max}); fixture cannot discriminate the bug"
    );

    let any_nan_identity = ao_identity.iter().any(|v| v.is_nan());
    let any_nan_rotated = ao_rotated.iter().any(|v| v.is_nan());
    assert!(!any_nan_identity, "identity AO has NaN samples");
    assert!(!any_nan_rotated, "rotated AO has NaN samples");
}
