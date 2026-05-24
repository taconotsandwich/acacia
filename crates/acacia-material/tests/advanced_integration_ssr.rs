//! Integration test: screen-space reflections on a planar mirror.
//!
//! > Render a flat mirror-like surface with `roughness = 0` and assert that
//! > the SSR result texture reproduces the reflected geometry for rays that
//! > stay within the screen, and falls back to the environment map color for
//! > rays that exit the screen.
//!
//! The env-map fallback is now wired up in `shaders/post/ssr.wgsl`: on a
//! ray miss the shader samples the bound `texture_cube` in the reflected
//! direction (in world space). The cubemap is sourced from the scene's
//! `Skybox` resource; if no skybox is present the SSR feature substitutes a
//! neutral-grey default cubemap so the shader can always sample binding 6.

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

#[path = "advanced_integration_ssr/default_envmap.rs"]
mod default_envmap;
#[path = "advanced_integration_ssr/envmap_miss.rs"]
mod envmap_miss;
#[path = "advanced_integration_ssr/roughness.rs"]
mod roughness;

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
            eprintln!("skipping SSR integration test: no adapter available");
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
    // Under the identity camera used by these fixtures, world +Z coincides
    // with view +Z so the upload value is the same either way; the
    // regression_ssr_camera_rotation test exercises a rotated camera that
    // would expose the difference.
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
        label: Some("ssr_result_readback"),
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

fn pixel_magnitude(p: [f32; 4]) -> f32 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// Build a 1x1x6 cubemap whose every face is a single colour and bind it
/// into the `TextureStore`, then insert a `Skybox` resource pointing at it.
/// The returned handle stores the texture in the store; the SSR feature
/// will create a `Cube`-dimension view on demand.
fn install_solid_color_skybox(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    world: &mut acacia_ecs::World,
    rgba: [u8; 4],
) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "ssr_envmap_fixture",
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
            &rgba,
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
