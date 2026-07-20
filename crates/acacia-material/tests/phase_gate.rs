//! Phase gate integration tests for phases 6g (render infrastructure)
//! and 7d (unlit rendering).

use acacia_core::AssetId;
use acacia_material::features::{
    CompositeFeature, OpaqueUnlitFeature, TonemapFeature, TransparentFeature,
};
use acacia_material::{
    create_white_fallback_texture, AlphaMode, CameraUniformBuffer, CameraUniforms, DrawLists,
    FullscreenPipelineRes, MaterialStore, SkyboxPipelineRes, UnlitMaterial, UnlitPipelineRes,
    UnlitPlugin,
};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{
    Camera3D, CameraClearMode, FrameTargetDescriptor, Frustum, MaterialId, MeshFilter,
    MeshRenderer, Projection, RenderFeature, RenderGraphPlugin, RenderPipeline, VisibilityBitset,
};

use acacia_app::App;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_loader::Handle;
use glam::{Quat, Vec3};

#[path = "phase_gate/arp.rs"]
mod arp;
#[path = "phase_gate/contracts.rs"]
mod contracts;
#[path = "phase_gate/directional.rs"]
mod directional;
#[path = "phase_gate/full_pipeline.rs"]
mod full_pipeline;
#[path = "phase_gate/point.rs"]
mod point;
#[path = "phase_gate/render_scene.rs"]
mod render_scene;
#[path = "phase_gate/shadow_clear.rs"]
mod shadow_clear;
#[path = "phase_gate/skybox.rs"]
mod skybox;
#[path = "phase_gate/spot.rs"]
mod spot;
#[path = "phase_gate/viewport.rs"]
mod viewport;

fn try_init_gpu() -> Option<&'static acacia_gpu::GpuDevice> {
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<acacia_gpu::GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match acacia_gpu::GpuDevice::new(None) {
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
            eprintln!("skipping GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &mut acacia_gpu::TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
) -> acacia_gpu::TextureHandle {
    textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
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
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn fill_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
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
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_staging"),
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

fn read_depth32_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("depth_readback_staging"),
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
            aspect: wgpu::TextureAspect::DepthOnly,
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
        let dst_start = row * width as usize;
        for column in 0..width as usize {
            let offset = src_start + column * 4;
            result[dst_start + column] = f32::from_ne_bytes([
                mapped[offset],
                mapped[offset + 1],
                mapped[offset + 2],
                mapped[offset + 3],
            ]);
        }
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

fn assert_pixel_near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    for channel in 0..4 {
        let delta = actual[channel].abs_diff(expected[channel]);
        assert!(
            delta <= tolerance,
            "channel {channel}: expected {expected:?}, got {actual:?}, delta {delta}"
        );
    }
}

fn read_rgba16f_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<[f32; 4]> {
    let unpadded_bytes_per_row = width * 8; // 4 channels * 2 bytes (f16)
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("hdr_readback_staging"),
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
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        for column in 0..width as usize {
            let offset = src_start + column * 8;
            let mut px = [0f32; 4];
            for (channel, component) in px.iter_mut().enumerate() {
                let off = offset + channel * 2;
                let bits = u16::from_le_bytes([mapped[off], mapped[off + 1]]);
                *component = half_to_f32(bits);
            }
            result[row * width as usize + column] = px;
        }
    }
    result
}

/// Decode an IEEE-754 binary16 value into `f32`.
fn half_to_f32(bits: u16) -> f32 {
    let sign = (bits >> 15) & 0x1;
    let exponent = (bits >> 10) & 0x1f;
    let mantissa = bits & 0x3ff;
    let sign_f = if sign == 1 { -1.0 } else { 1.0 };
    if exponent == 0 {
        // Subnormal / zero.
        sign_f * (mantissa as f32) * 2f32.powi(-24)
    } else if exponent == 0x1f {
        if mantissa == 0 {
            sign_f * f32::INFINITY
        } else {
            f32::NAN
        }
    } else {
        sign_f * (1.0 + (mantissa as f32) / 1024.0) * 2f32.powi(exponent as i32 - 15)
    }
}

/// Build a flat canonical surface-vertex quad with the given
/// world-space corners and a constant normal/color. Corners are listed CCW when
/// viewed from the side the normal faces, producing two front-facing triangles.
fn quad_vertex_data(
    corners: [[f32; 3]; 4],
    normal: [f32; 3],
    color: [f32; 4],
) -> (Vec<u8>, Vec<u32>) {
    let uvs = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let indices = vec![0u32, 1, 2, 0, 2, 3];
    let normals = [normal; 4];
    let tangents = acacia_mesh::generate_tangents(&corners, &normals, &uvs, &indices);
    let mut data = Vec::new();
    for (i, corner) in corners.iter().enumerate() {
        data.extend_from_slice(bytemuck::bytes_of(corner));
        data.extend_from_slice(bytemuck::bytes_of(&normal));
        data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        data.extend_from_slice(bytemuck::bytes_of(&color));
        data.extend_from_slice(bytemuck::bytes_of(&tangents[i]));
    }
    (data, indices)
}
