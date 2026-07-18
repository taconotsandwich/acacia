//! GPU-driven instanced draw proof (spec task #4: "make mesh draws GPU-driven
//! for the homogeneous case").
//!
//! This is the safety-net for the homogeneous GPU-driven path: N instances of
//! ONE mesh + ONE unlit material, drawn with a SINGLE `draw_indexed_indirect`
//! whose `instance_count` is produced by the GPU culling compute pass rather
//! than the CPU. It wires BOTH `GpuCullFeature` (frustum only; HiZ off) and
//! `OpaqueUnlitFeature` into one graph, opts in via the `GpuDrivenDraw`
//! resource, executes, and asserts:
//!
//!   1. (primary) `indirect_args.instance_count` equals the number of
//!      in-frustum instances -- proving the draw consumed the GPU-computed
//!      count and the previously-dead `visible_instances` buffer.
//!   2. (secondary) the color attachment shows the visible instances covering
//!      their expected screen regions while culled instances' would-be regions
//!      stay at the clear colour.
//!
//! The `indirect_args` buffer is read back by capturing the resolved
//! `wgpu::Buffer` from inside a graph pass closure (the render graph releases
//! its handle after execute via `release_handle`, which keeps the underlying
//! wgpu buffer alive through refcounting while our clone holds it). After the
//! graph submits, the test copies that buffer into a MAP_READ staging buffer.
//!
//! Skips cleanly when no GPU adapter is present, matching the other GPU tests
//! in this crate.

use std::sync::{Arc, Mutex, OnceLock};

use acacia_core::AssetId;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DrawCommand, DrawLists, GpuDrivenDraw, InstanceGpuBuffer,
    MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind, OpaqueUnlitFeature, SortKey,
    UnlitMaterial, UnlitPipelineRes,
};
use acacia_mesh::{plane_mesh, BoundingBox, Mesh, VertexFormat};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::gpu_cull::GpuCullFeature;
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{
    InstanceBuffer, InstanceData, MaterialId, RenderFeature, RenderTargetSettings,
};
use glam::{Mat4, Quat, Vec3};

#[path = "gpu_driven_instanced_draw/culled_count.rs"]
mod culled_count;

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Vivid base colour for the quads (pure green). The unlit shader writes
/// `base_color * vertex_color`; vertex colour defaults to white, so the output
/// is `base_color` verbatim into the linear Rgba8Unorm attachment.
const QUAD_COLOR: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
/// Distinct clear colour (dark magenta) so quad-vs-background is unambiguous.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.1,
    g: 0.0,
    b: 0.2,
    a: 1.0,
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
            eprintln!("skipping gpu_driven_instanced_draw test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// A camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin in model space.
fn facing_quad(half: f32) -> Mesh {
    let positions = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 4];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let indices = vec![0, 1, 2, 2, 3, 0];
    let _ = plane_mesh(); // keep the dependency honest: same vertex format
    Mesh {
        positions,
        normals,
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: BoundingBox {
            min: [-half, -half, 0.0],
            max: [half, half, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

/// Upload a `Mesh` directly into a `GpuMesh`, mirroring
/// `MeshGpuStore::get_or_upload` without the asset-handle machinery.
fn upload_mesh(gpu: &GpuDevice, buffers: &mut BufferStore, mesh: &Mesh) -> GpuMesh {
    let vertex_data = mesh.interleaved_vertex_data();
    let index_data = bytemuck::cast_slice::<u32, u8>(&mesh.indices);
    let vertex_buffer =
        buffers.create_init(gpu, "quad_vertex", &vertex_data, wgpu::BufferUsages::VERTEX);
    let index_buffer =
        buffers.create_init(gpu, "quad_index", index_data, wgpu::BufferUsages::INDEX);
    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: mesh.vertex_count() as u32,
        index_count: mesh.index_count() as u32,
        vertex_format: mesh.vertex_format,
    }
}

/// Read back an Rgba8Unorm texture into a flat RGBA byte vec (row-major,
/// unpadded), undoing wgpu's row alignment.
fn read_rgba8(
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
        label: Some("gpu_driven_readback"),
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
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height as usize {
        let src = y * padded_bytes_per_row as usize;
        let dst = y * (width * 4) as usize;
        out[dst..dst + (width * 4) as usize]
            .copy_from_slice(&mapped[src..src + (width * 4) as usize]);
    }
    out
}

/// Copy the first 8 bytes of `indirect_args` (index_count, instance_count)
/// into a MAP_READ staging buffer and return the `instance_count` field.
fn read_instance_count(gpu: &GpuDevice, indirect: &wgpu::Buffer) -> u32 {
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("indirect_args_staging"),
        size: 20,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_buffer_to_buffer(indirect, 0, &staging, 0, 20);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    // `instance_count` is the second u32 in `DrawIndexedIndirectArgs`.
    let bytes: [u8; 4] = mapped[4..8].try_into().unwrap();
    u32::from_le_bytes(bytes)
}

/// Push an instance of the shared mesh at `position` with the supplied bounds.
fn push_instance(buffer: &mut InstanceBuffer, position: Vec3, half: f32) {
    let model = Mat4::from_translation(position);
    // Bounding sphere of the centred quad of half-extent `half`: centre at the
    // translated origin, radius = the quad's diagonal half-extent.
    let radius = (half * half + half * half).sqrt();
    buffer.push(InstanceData {
        model_matrix: model.to_cols_array_2d(),
        bounds_center: position.to_array(),
        bounds_radius: radius,
        mesh_id: 0,
        material_id: 0,
        entity_index: 0,
        lod_level: 0,
        crossfade_factor: 0.0,
        _padding: [0.0; 3],
    });
}

fn channels_close(a: [u8; 4], rgb: [u8; 3], tol: u8) -> bool {
    a[0].abs_diff(rgb[0]) <= tol && a[1].abs_diff(rgb[1]) <= tol && a[2].abs_diff(rgb[2]) <= tol
}

/// 1x1 white texture used to satisfy the unlit material's texture binding slot
/// (the material has `has_texture = 0`, so it is never sampled).
fn white_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "gpu_driven_white",
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    textures
        .write(
            gpu,
            handle,
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    handle
}
